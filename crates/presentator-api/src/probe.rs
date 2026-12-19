use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use presentator_application::commands::{
    AppCommand, CommandReply, FleetCommand, ShowCommand,
};
use presentator_application::effects::{EffectStatus, PlatformEffectResult};
use presentator_application::material_runtime::{MaterialCommand, MaterialEffect};
use presentator_application::runtime::ApplicationHandle;
use presentator_core::material::MaterialKind;
use presentator_core::AppMode;
use presentator_fleet::registry::{AgentConnectionState, AgentRecord};
use presentator_fleet::FleetEvent;
use sha2::{Digest, Sha256};

use crate::commands::{
    MaterialFileInput, ShowTarget, SyncLimits, UserCommand, UserWorkflowAdapter,
};
use crate::error::{ApiErrorCode, ApiResult};
use crate::events::FrontendEvent;
use crate::identity::{CommandId, JsId};
use crate::lifecycle::ApplicationRuntimeOwner;
use crate::resources::{
    ImageFormatDto, PreviewResource, PreviewResourceMetadata, PreviewResourceRef,
    PreviewResourceRequest,
};
use crate::secrets::SecretCommandRequest;
use crate::snapshots::RuntimeLifecycleDto;
use crate::submission::{
    ApplicationApi, CancelCommandRequest, CancellationStatus, CommandReceipt, CommandRequest,
    CommandResultRequest, CommandStatus,
};
use crate::trusted::{
    effect_identity, MaterialEffectExecutor, PlatformEffectExecutor, TrustedEffectDispatcher,
    TrustedEffectIdentity, TrustedExecution, TrustedResult,
};
use crate::version::APPLICATION_API_VERSION;

struct ProbeWorkflowAdapter {
    slides_root: PathBuf,
    image: Vec<u8>,
}

impl UserWorkflowAdapter for ProbeWorkflowAdapter {
    fn slides_root(&self) -> ApiResult<PathBuf> {
        Ok(self.slides_root.clone())
    }

    fn preview_resource(&self, resource: &PreviewResourceRef) -> ApiResult<PreviewResource> {
        Ok(PreviewResource {
            metadata: PreviewResourceMetadata {
                resource: resource.clone(),
                width: 1,
                height: 1,
                format: ImageFormatDto::Png,
            },
            bytes: self.image.clone(),
        })
    }
}

#[derive(Default)]
struct RecordingPlatformExecutor {
    identities: Arc<Mutex<Vec<TrustedEffectIdentity>>>,
}

impl PlatformEffectExecutor for RecordingPlatformExecutor {
    fn execute(
        &mut self,
        effect: presentator_application::effects::PlatformEffect,
    ) -> TrustedExecution {
        self.identities
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .push(effect_identity(&effect, std::time::Instant::now()));
        let id = effect.id();
        let generation = effect.generation();
        TrustedExecution::with_results(vec![TrustedResult::Platform(AppCommand::Show(
            ShowCommand::EffectResult(PlatformEffectResult {
                id,
                generation,
                status: EffectStatus::Completed,
                error: None,
            }),
        ))])
    }
}

#[derive(Default)]
struct RecordingMaterialExecutor;

impl MaterialEffectExecutor for RecordingMaterialExecutor {
    fn execute(&mut self, effect: MaterialEffect) -> TrustedExecution {
        match effect {
            MaterialEffect::PrepareMaterial {
                id,
                generation,
                path,
                ..
            } => {
                let pages = if path
                    .extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("pdf"))
                {
                    2
                } else {
                    1
                };
                TrustedExecution::with_results(vec![TrustedResult::Material(
                    AppCommand::Material(MaterialCommand::PreparationFinished {
                        id,
                        generation,
                        result: Ok((None, pages)),
                        linked: Vec::new(),
                    }),
                )])
            }
            MaterialEffect::HashMaterial {
                id,
                generation,
                path,
            } => {
                let bytes = std::fs::read(&path).unwrap_or_default();
                let sha256 = format!("{:x}", Sha256::digest(&bytes));
                TrustedExecution::with_results(vec![TrustedResult::Material(
                    AppCommand::Material(MaterialCommand::IdentityReady {
                        id,
                        generation,
                        sha256,
                        size: bytes.len() as u64,
                    }),
                )])
            }
        }
    }
}

pub fn run() -> Result<String, String> {
    let dir = std::env::temp_dir().join(format!(
        "presentator-application-api-probe-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|error| format!("api probe dir: {error}"))?;
    let result = run_in(&dir);
    let _ = std::fs::remove_dir_all(&dir);
    result
}

fn run_in(dir: &Path) -> Result<String, String> {
    let mut checks = Vec::new();
    let dependencies = presentator_application::probe::probe_dependencies(dir);
    let adapter = Arc::new(ProbeWorkflowAdapter {
        slides_root: dir.join("slides"),
        image: tiny_png().to_vec(),
    });
    let owner = ApplicationRuntimeOwner::new();
    let api = owner
        .start_with(adapter.clone(), || {
            ApplicationHandle::start(
                AppMode::Controller,
                None,
                Arc::new(|| {}),
                dependencies.clone(),
            )
        })
        .map_err(|error| format!("api startup: {error}"))?;
    let identities = Arc::new(Mutex::new(Vec::new()));
    let mut effects = TrustedEffectDispatcher::new(
        api.handle.clone(),
        Box::new(RecordingPlatformExecutor {
            identities: identities.clone(),
        }),
        Box::new(RecordingMaterialExecutor),
    );

    // 1–2: настоящий headless Runtime и первичный read-only snapshot.
    let initial = api.snapshot();
    check(&mut checks, "01_startup_without_egui")?;
    require(
        initial.runtime_instance_id == api.runtime_instance_id()
            && initial.lifecycle == RuntimeLifecycleDto::Running,
        "начальный Runtime не Running",
    )?;
    check(&mut checks, "02_initial_snapshot")?;
    let settle_deadline = Instant::now() + Duration::from_secs(2);
    while api.snapshot().revision.to_u64() == 0 && Instant::now() < settle_deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    let settled_revision = api.snapshot().revision;
    require(settled_revision.to_u64() > 0, "начальная публикация Runtime не завершилась")?;
    std::thread::sleep(Duration::from_millis(1_300));
    require(
        api.snapshot().revision == settled_revision,
        format!(
            "idle Runtime изменил revision после стабилизации: {} -> {}",
            settled_revision,
            api.snapshot().revision
        ),
    )?;
    check(&mut checks, "02_idle_revision_stable")?;

    // P0 backpressure: once a terminal result encounters Busy, already drained
    // effects must remain in the runtime queue and execute exactly once later.
    #[cfg(debug_assertions)]
    {
        let before = identities
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .len();
        api.handle
            .try_submit(AppCommand::DiagnosticHold(Duration::from_millis(900)))
            .map_err(|error| format!("backpressure hold: {error:?}"))?;
        presentator_application::probe::set_probe_audio_apply_delay(0);
        let mut accepted = 0usize;
        while accepted < 600 {
            match api.handle.try_submit(AppCommand::Audio(
                presentator_application::audio::AudioCommand::Toggle,
            )) {
                Ok(_) => accepted += 1,
                Err(_) => break,
            }
        }
        require(accepted > 0, "backpressure: input queue не заполнилась")?;
        let effects_count = 12u64;
        for index in 0..effects_count {
            api.handle
                .test_push_platform_effect(
                    presentator_application::effects::PlatformEffect::SceneMaterialStarted {
                        id: 90_000 + index,
                        generation: 1,
                        group_id: 0,
                        material_sha256: "0".repeat(64),
                        expires_at: Instant::now() + Duration::from_secs(10),
                    },
                )
                .map_err(|error| error.to_string())?;
        }
        std::thread::sleep(Duration::from_millis(20));
        let first = effects.pump(16);
        require(
            first.pending_results > 0,
            "backpressure: Busy не создал pending result",
        )?;
        let deadline = Instant::now() + Duration::from_secs(8);
        let mut delivered = 0usize;
        while Instant::now() < deadline {
            let report = effects.pump(32);
            delivered = identities
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .len()
                .saturating_sub(before);
            if report.pending_results == 0 && delivered >= effects_count as usize {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        require(
            delivered == effects_count as usize,
            format!(
                "backpressure потерял effects: executed={delivered} expected={effects_count}"
            ),
        )?;
        check(&mut checks, "30_effect_backpressure_no_loss")?;
    }

    // P0 request identity: after both request history and tombstones evict an
    // entry, an old client_sequence must not execute as a new intention.
    {
        let session = "probe-frontend-session";
        for index in 0..600u64 {
            let sequence = index + 1;
            let request_id = format!("evict-{index}");
            api.submit(CommandRequest {
                api_version: APPLICATION_API_VERSION,
                runtime_instance_id: api.runtime_instance_id(),
                request_id: request_id.clone(),
                frontend_session_id: Some(session.into()),
                client_sequence: Some(JsId::from_u64(sequence)),
                command: UserCommand::SetLocalPlaybackEnabled { enabled: true },
            })
            .map_err(|error| format!("eviction submit {index}: {error}"))?;
            wait_receipt(&api, &request_id, CommandStatus::Accepted)?;
        }
        let replay = api.submit(CommandRequest {
            api_version: APPLICATION_API_VERSION,
            runtime_instance_id: api.runtime_instance_id(),
            request_id: "evict-0".into(),
            frontend_session_id: Some(session.into()),
            client_sequence: Some(JsId::from_u64(1)),
            command: UserCommand::Next,
        });
        require(
            replay.as_ref().err().is_some_and(|error| {
                error.code == ApiErrorCode::ResultUnavailable
            }),
            "устаревший client_sequence после eviction не отклонён",
        )?;
        check(&mut checks, "31_request_sequence_survives_eviction")?;
    }

    // 3: полный stable snapshot и пользовательская команда проходят JSON.
    let snapshot_json = serde_json::to_string(&initial).map_err(|error| error.to_string())?;
    let snapshot_roundtrip: crate::ApplicationSnapshotDto =
        serde_json::from_str(&snapshot_json).map_err(|error| error.to_string())?;
    require(
        snapshot_roundtrip.revision == initial.revision,
        "snapshot JSON revision не совпадает",
    )?;
    let command_json = serde_json::to_string(&UserCommand::Next).map_err(|error| error.to_string())?;
    require(
        serde_json::from_str::<UserCommand>(&command_json).map_err(|error| error.to_string())?
            == UserCommand::Next,
        "UserCommand JSON round-trip не совпадает",
    )?;
    check(&mut checks, "03_json_roundtrip")?;

    // 4: значения выше JS safe integer и u64::MAX остаются decimal strings.
    for value in [9_007_199_254_740_992_u64, u64::MAX] {
        let id = JsId::from_u64(value);
        let json = serde_json::to_string(&id).map_err(|error| error.to_string())?;
        require(json == format!("\"{value}\""), "u64 сериализован как number")?;
        let roundtrip: JsId = serde_json::from_str(&json).map_err(|error| error.to_string())?;
        require(roundtrip.to_u64() == value, "u64 round-trip потерял точность")?;
    }
    require(
        initial.runtime_instance_id.to_u64() > 9_007_199_254_740_991,
        "probe RuntimeInstanceId не покрывает большой диапазон",
    )?;
    check(&mut checks, "04_u64_identity_safe_for_js")?;

    // 5–6: версия и недопустимая команда отклоняются до исполнения.
    let invalid_version = api.submit(CommandRequest {
        api_version: APPLICATION_API_VERSION + 1,
        runtime_instance_id: api.runtime_instance_id(),
        request_id: "invalid-version".into(),
        frontend_session_id: None,
        client_sequence: None,
        command: UserCommand::Next,
    });
    require(
        invalid_version
            .as_ref()
            .err()
            .is_some_and(|error| error.code == ApiErrorCode::InvalidVersion),
        "неверная версия не отклонена",
    )?;
    check(&mut checks, "05_invalid_api_version")?;
    let invalid = api.submit(CommandRequest {
        api_version: APPLICATION_API_VERSION,
        runtime_instance_id: api.runtime_instance_id(),
        request_id: "invalid-command".into(),
        frontend_session_id: None,
        client_sequence: None,
        command: UserCommand::GoToSlide { slide: 0 },
    });
    require(
        invalid.as_ref().err().is_some_and(|error| {
            error.code == ApiErrorCode::InvalidRequest
        }),
        "недопустимая команда не отклонена",
    )?;
    check(&mut checks, "06_invalid_command")?;

    // 7: Queued/Pending/Accepted — разные фазы одного CommandId.
    presentator_application::probe::set_probe_audio_apply_delay(120);
    api.handle
        .try_submit(AppCommand::Audio(
            presentator_application::audio::AudioCommand::Toggle,
        ))
        .map_err(|error| format!("pending audio gate: {error:?}"))?;
    let basic = api
        .submit(CommandRequest {
            api_version: APPLICATION_API_VERSION,
            runtime_instance_id: api.runtime_instance_id(),
            request_id: "basic-accepted".into(),
            frontend_session_id: None,
            client_sequence: None,
            command: UserCommand::AudioSetVolume { volume: 73 },
        })
        .map_err(|error| error.to_string())?;
    require(basic.status == CommandStatus::Queued, "submit не вернул Queued")?;
    let pending = api
        .command_result(CommandResultRequest {
            api_version: APPLICATION_API_VERSION,
            runtime_instance_id: api.runtime_instance_id(),
            request_id: "basic-accepted".into(),
        })
        .map_err(|error| error.to_string())?;
    require(pending.status == CommandStatus::Pending, "ожидался Pending")?;
    let accepted = wait_receipt(&api, "basic-accepted", CommandStatus::Accepted)?;
    check(&mut checks, "07_queued_pending_accepted")?;
    let mut overflow_subscription = api
        .subscribe_events(4)
        .map_err(|error| error.to_string())?;

    // 8: bounded input возвращает Busy, уже принятые команды не теряются.
    presentator_application::probe::set_probe_audio_apply_delay(250);
    api.handle
        .try_submit(AppCommand::Audio(
            presentator_application::audio::AudioCommand::Toggle,
        ))
        .map_err(|error| format!("busy audio gate: {error:?}"))?;
    let mut queued_ids = Vec::new();
    let mut busy = None;
    for attempt in 0..4 {
        for _ in 0..1024 {
            match api.handle.try_submit(AppCommand::Audio(
                presentator_application::audio::AudioCommand::Toggle,
            )) {
                Ok(id) => queued_ids.push(id),
                Err(_) => break,
            }
        }
        let request_id = format!("busy-rejected-{attempt}");
        let receipt = api
            .submit(CommandRequest {
                api_version: APPLICATION_API_VERSION,
                runtime_instance_id: api.runtime_instance_id(),
                request_id: request_id.clone(),
                frontend_session_id: None,
                client_sequence: None,
                command: UserCommand::AudioToggle,
            })
            .map_err(|error| error.to_string())?;
        if receipt.status == CommandStatus::Busy {
            busy = Some(receipt);
            break;
        }
        wait_receipt(&api, &request_id, CommandStatus::Accepted)?;
    }
    require(busy.is_some(), "переполнение не вернуло Busy")?;
    require(
        wait_until(Duration::from_secs(4), || {
            queued_ids
                .iter()
                .all(|id| api.handle.command_result(*id).is_some())
        }),
        "принятые до Busy команды потеряны",
    )?;
    check(&mut checks, "08_busy_preserves_accepted")?;

    // 9: duplicate identity возвращает исходный CommandId и не исполняется повторно.
    let duplicate = api
        .submit(CommandRequest {
            api_version: APPLICATION_API_VERSION,
            runtime_instance_id: api.runtime_instance_id(),
            request_id: "basic-accepted".into(),
            frontend_session_id: None,
            client_sequence: None,
            command: UserCommand::AudioSetVolume { volume: 73 },
        })
        .map_err(|error| error.to_string())?;
    require(
        duplicate.command_id == accepted.command_id
            && matches!(
                duplicate.status,
                CommandStatus::Accepted | CommandStatus::ResultUnavailable
            ),
        "duplicate request повторил или потерял команду",
    )?;
    let conflict = api.submit(CommandRequest {
        api_version: APPLICATION_API_VERSION,
        runtime_instance_id: api.runtime_instance_id(),
        request_id: "basic-accepted".into(),
        frontend_session_id: None,
        client_sequence: None,
        command: UserCommand::AudioSetVolume { volume: 74 },
    });
    require(conflict.is_err(), "request identity conflict не отклонён")?;
    check(&mut checks, "09_duplicate_request_identity")?;

    // 10: bounded result/request history возвращает явный ResultUnavailable.
    for index in 0..270 {
        let request_id = format!("evict-{index}");
        let receipt = api
            .submit(CommandRequest {
                api_version: APPLICATION_API_VERSION,
                runtime_instance_id: api.runtime_instance_id(),
                request_id: request_id.clone(),
                frontend_session_id: None,
                client_sequence: None,
                command: UserCommand::AudioSetVolume { volume: 70 },
            })
            .map_err(|error| error.to_string())?;
        require(receipt.status == CommandStatus::Queued, "history command Busy")?;
        wait_receipt(&api, &request_id, CommandStatus::Accepted)?;
    }
    let evicted = api
        .command_result(CommandResultRequest {
            api_version: APPLICATION_API_VERSION,
            runtime_instance_id: api.runtime_instance_id(),
            request_id: "evict-0".into(),
        })
        .map_err(|error| error.to_string())?;
    require(
        evicted.status == CommandStatus::ResultUnavailable,
        "вытесненный результат не обозначен",
    )?;
    check(&mut checks, "10_result_evicted_from_history")?;

    // 11–13: cancellation только pending intent; unknown id не регистрируется.
    {
        presentator_application::probe::set_probe_audio_apply_delay(150);
        api.handle
            .try_submit(AppCommand::Audio(
                presentator_application::audio::AudioCommand::Toggle,
            ))
            .map_err(|error| format!("cancel audio gate: {error:?}"))?;
        let cancel = api
            .submit(CommandRequest {
                api_version: APPLICATION_API_VERSION,
                runtime_instance_id: api.runtime_instance_id(),
                request_id: "cancel-before".into(),
                frontend_session_id: None,
                client_sequence: None,
                command: UserCommand::AudioToggle,
            })
            .map_err(|error| error.to_string())?;
        let cancellation = api
            .cancel(CancelCommandRequest {
                api_version: APPLICATION_API_VERSION,
                runtime_instance_id: api.runtime_instance_id(),
                command_id: cancel.command_id.clone().expect("queued command id"),
            })
            .map_err(|error| error.to_string())?;
        require(
            cancellation.status == CancellationStatus::Requested,
            "cancel pending не принят",
        )?;
        wait_receipt(&api, "cancel-before", CommandStatus::Cancelled)?;
        check(&mut checks, "11_cancel_before_apply")?;
    }
    let last_applied = wait_receipt(&api, "evict-269", CommandStatus::Accepted)?;
    let after = api
        .cancel(CancelCommandRequest {
            api_version: APPLICATION_API_VERSION,
            runtime_instance_id: api.runtime_instance_id(),
            command_id: last_applied.command_id.clone().expect("accepted command id"),
        })
        .map_err(|error| error.to_string())?;
    require(
        after.status == CancellationStatus::AlreadyApplied,
        "cancel после apply затронул команду",
    )?;
    check(&mut checks, "12_cancel_after_apply")?;
    let unknown = api
        .cancel(CancelCommandRequest {
            api_version: APPLICATION_API_VERSION,
            runtime_instance_id: api.runtime_instance_id(),
            command_id: CommandId::from_u64(u64::MAX),
        })
        .map_err(|error| error.to_string())?;
    require(
        unknown.status == CancellationStatus::UnknownCommand,
        "unknown CommandId принят в cancelled set",
    )?;
    check(&mut checks, "13_unknown_command_id")?;

    // 14–15: медленный subscriber получает EventGap даже без новой активности.
    std::thread::sleep(Duration::from_millis(100));
    let gap = overflow_subscription.poll(64).map_err(|error| error.to_string())?;
    require(gap.resync_required, "переполнение не потребовало resync")?;
    require(
        gap.events
            .iter()
            .any(|event| event.event == FrontendEvent::EventGap),
        "EventGap не доставлен",
    )?;
    check(&mut checks, "14_event_queue_overflow")?;
    require(
        api.snapshot().metrics.event_gaps.to_u64() > 0,
        "Runtime не зафиксировал переполнение event queue",
    )?;
    check(&mut checks, "15_event_gap_without_new_activity")?;

    // 16: reconnect начинается с полного snapshot и согласованного cursor.
    let previous_subscription = overflow_subscription.id();
    drop(overflow_subscription);
    let (reconnected_snapshot, mut subscription_a) = api
        .snapshot_and_subscribe(64)
        .map_err(|error| error.to_string())?;
    require(
        subscription_a.id() != previous_subscription
            && reconnected_snapshot.revision.to_u64() > 0,
        "reconnect не создал согласованный snapshot/cursor",
    )?;
    check(&mut checks, "16_reconnect_full_snapshot")?;

    // 17: две подписки получают одно событие независимо.
    let mut subscription_b = api
        .subscribe_events(64)
        .map_err(|error| error.to_string())?;
    submit_simple(&api, "subscriptions", UserCommand::AudioSetVolume { volume: 71 })?;
    wait_receipt(&api, "subscriptions", CommandStatus::Accepted)?;
    let events_a = subscription_a.poll(256).map_err(|error| error.to_string())?;
    let events_b = subscription_b.poll(256).map_err(|error| error.to_string())?;
    let state_a = events_a.events.iter().find_map(|event| match event.event {
        FrontendEvent::StateChanged { .. } => Some(event.sequence.clone()),
        _ => None,
    });
    let state_b = events_b.events.iter().find_map(|event| match event.event {
        FrontendEvent::StateChanged { .. } => Some(event.sequence.clone()),
        _ => None,
    });
    require(
        state_a.is_some() && state_a == state_b,
        "подписки потеряли общее событие",
    )?;
    check(&mut checks, "17_two_subscriptions_no_stealing")?;

    // 18: переполнение медленного subscriber не влияет на соседнюю подписку.
    let mut slow = api.subscribe_events(1).map_err(|error| error.to_string())?;
    for index in 0..5 {
        submit_simple(
            &api,
            &format!("slow-{index}"),
            UserCommand::AudioSetVolume { volume: 72 },
        )?;
    }
    std::thread::sleep(Duration::from_millis(50));
    let fast_batch = subscription_a.poll(256).map_err(|error| error.to_string())?;
    let slow_batch = slow.poll(256).map_err(|error| error.to_string())?;
    require(
        !fast_batch.resync_required && slow_batch.resync_required,
        "медленный subscriber повлиял на быстрый или не получил gap",
    )?;
    check(&mut checks, "18_slow_subscriber_bounded")?;

    // 25 готовится заранее: настоящие material effects и preview resource identity.
    let pdf_path = dir.join("deck.pdf");
    let image_path = dir.join("image.png");
    std::fs::write(&pdf_path, b"%PDF-1.4\n%%probe\n").map_err(|error| error.to_string())?;
    std::fs::write(&image_path, tiny_png()).map_err(|error| error.to_string())?;
    submit_simple(
        &api,
        "add-materials",
        UserCommand::AddMaterials {
            files: vec![
                MaterialFileInput {
                    path: pdf_path.clone(),
                    name: Some("deck.pdf".into()),
                },
                MaterialFileInput {
                    path: image_path.clone(),
                    name: Some("image.png".into()),
                },
            ],
        },
    )?;
    wait_receipt(&api, "add-materials", CommandStatus::Accepted)?;
    // Event path нужен для durable autosave/shutdown. Без него material save
    // честно завершается ошибкой и shutdown не может быть confirmed.
    submit_simple(
        &api,
        "save-event-before-shutdown",
        UserCommand::SaveEventAs {
            path: dir.join("event.json"),
        },
    )?;
    wait_receipt(&api, "save-event-before-shutdown", CommandStatus::Accepted)?;
    require(
        wait_until(Duration::from_secs(3), || {
            effects.pump(16);
            let snapshot = api.handle.snapshot();
            snapshot.materials.materials.len() == 2
                && snapshot
                    .materials
                    .materials
                    .iter()
                    .all(|material| material.ready() && material.sha256.is_some())
        }),
        "materials не получили preparation/SHA identity",
    )?;
    let (pdf_id, image_id) = {
        let snapshot = api.snapshot();
        let pdf = snapshot
            .materials
            .items
            .iter()
            .find(|material| material.kind == "pdf")
            .expect("pdf material");
        let image = snapshot
            .materials
            .items
            .iter()
            .find(|material| material.kind == "image")
            .expect("image material");
        (pdf.id.clone(), image.id.clone())
    };
    submit_simple(
        &api,
        "preview-image",
        UserCommand::SelectPreviewMaterial {
            material_id: Some(image_id.clone()),
            slide: None,
        },
    )?;
    let current_resource = loop {
        if let Some(resource) = api.snapshot().preview.resource {
            break resource;
        }
        effects.pump(16);
        std::thread::sleep(Duration::from_millis(5));
    };
    let resource_response = api
        .preview_resource(PreviewResourceRequest {
            api_version: APPLICATION_API_VERSION,
            runtime_instance_id: api.runtime_instance_id(),
            resource: current_resource.clone(),
        })
        .map_err(|error| error.to_string())?;
    require(
        resource_response.metadata.width == 1
            && resource_response.metadata.format == ImageFormatDto::Png
            && !resource_response.bytes.is_empty(),
        "preview resource не прошёл validation",
    )?;
    submit_simple(
        &api,
        "preview-pdf",
        UserCommand::SelectPreviewMaterial {
            material_id: Some(pdf_id.clone()),
            slide: None,
        },
    )?;
    require(
        wait_until(Duration::from_secs(1), || {
            api.snapshot()
                .preview
                .resource
                .is_some_and(|resource| resource != current_resource)
        }),
        "preview target не сменился",
    )?;
    let stale_resource = api.preview_resource(PreviewResourceRequest {
        api_version: APPLICATION_API_VERSION,
        runtime_instance_id: api.runtime_instance_id(),
        resource: current_resource,
    });
    require(
        stale_resource
            .as_ref()
            .err()
            .is_some_and(|error| error.code == ApiErrorCode::StaleIdentity),
        "устаревший preview resource не отклонён",
    )?;
    check(&mut checks, "25_preview_resource_validation")?;

    // 14: StartShow без Fleet/Agent использует существующий standalone
    // PlaybackRuntime, а не пустую сетевую группу.
    submit_simple(
        &api,
        "local-playback-enable",
        UserCommand::SetLocalPlaybackEnabled { enabled: true },
    )?;
    wait_receipt(&api, "local-playback-enable", CommandStatus::Accepted)?;
    submit_simple(
        &api,
        "local-start",
        UserCommand::StartShow {
            material_id: pdf_id.clone(),
        },
    )?;
    wait_receipt(&api, "local-start", CommandStatus::Accepted)?;
    require(
        api.snapshot().playback.standalone,
        "StartShow без Fleet не перешёл в standalone playback",
    )?;
    submit_simple(&api, "local-close", UserCommand::CloseShow)?;
    wait_receipt(&api, "local-close", CommandStatus::Accepted)?;
    wait_playback_idle(&api, &mut effects)?;
    check(&mut checks, "37_start_show_without_fleet_or_agents")?;

    // 20: frontend передаёт только MaterialId/target; Runtime формирует Start plan.
    let (fleet_tx, fleet_rx) = std::sync::mpsc::sync_channel(64);
    match api.handle.submit(AppCommand::Fleet(FleetCommand::Attach {
        receiver: fleet_rx,
        handle: None,
        reset: true,
    })) {
        CommandReply::Accepted { .. } => {}
        other => return Err(format!("Fleet Attach: {other:?}")),
    }
    submit_simple(
        &api,
        "sync-start",
        UserCommand::StartSync {
            limits: SyncLimits {
                max_parallel: 2,
                rate_mbit: 0,
            },
        },
    )?;
    wait_receipt(&api, "sync-start", CommandStatus::Accepted)?;
    fleet_tx
        .send(FleetEvent::ServerStarted {
            address: "127.0.0.1:1".into(),
        })
        .map_err(|error| error.to_string())?;
    let mut agent = AgentRecord::new("api-agent", "API Agent");
    agent.state = AgentConnectionState::Online;
    agent.session_id = u64::MAX;
    agent.capabilities.remote_show = true;
    agent.capabilities.file_transfer = true;
    agent.capabilities.pdf = true;
    agent.capabilities.remote_show_materials = vec![MaterialKind::Pdf];
    agent.capabilities.slide_sync = true;
    fleet_tx
        .send(FleetEvent::AgentUpsert(agent))
        .map_err(|error| error.to_string())?;
    api.handle.fleet_wake().wake();
    require(
        wait_until(Duration::from_secs(2), || {
            let snapshot = api.handle.snapshot();
            snapshot.fleet.server_running
                && snapshot
                    .fleet
                    .registry
                    .get("api-agent")
                    .is_some_and(|agent| agent.state == AgentConnectionState::Online)
        }),
        "Fleet observations не применены",
    )?;
    // Material observations and user commands use different queues. Wait for
    // published readiness before submitting the first scoped StartShow.
    ensure_probe_readiness(&api, &pdf_id, &["api-agent"])?;
    let start = api
        .submit(CommandRequest {
            api_version: APPLICATION_API_VERSION,
            runtime_instance_id: api.runtime_instance_id(),
            request_id: "start-show".into(),
            frontend_session_id: None,
            client_sequence: None,
            command: UserCommand::StartShowSelected {
                material_id: pdf_id.clone(),
                targets: vec![ShowTarget {
                    agent_id: "api-agent".into(),
                    display_mode: None,
                }],
            },
        })
        .map_err(|error| error.to_string())?;
    require(start.status == CommandStatus::Queued, "StartShow не принят")?;
    let start_accepted = wait_receipt(&api, "start-show", CommandStatus::Accepted)?;
    require(start_accepted.operation.is_some(), "StartShow не создал OperationId")?;
    let preparing = api.snapshot();
    let preparing = preparing.active_show.as_ref().expect("preparing show");
    let preparing_group = preparing.group_id.clone();
    let preparing_show = preparing.participants["api-agent"].show_id.clone();
    submit_simple(
        &api,
        "duplicate-preparing",
        UserCommand::StartShowSelected {
            material_id: pdf_id.clone(),
            targets: vec![ShowTarget {
                agent_id: "api-agent".into(),
                display_mode: None,
            }],
        },
    )?;
    let preparing_receipt = wait_receipt(&api, "duplicate-preparing", CommandStatus::Accepted)?;
    require(preparing_receipt.operation.is_none(), "Preparing duplicate создал OperationId")?;
    let preparing_after = api.snapshot();
    require(
        preparing_after.active_show.as_ref().is_some_and(|show| {
            show.group_id == preparing_group
                && show.participants["api-agent"].show_id == preparing_show
        }),
        "Preparing duplicate изменил GroupId/ShowId",
    )?;
    effects.pump(16);
    let active = api.snapshot();
    let active_show = active.active_show.as_ref().expect("active show");
    require(
        active_show.material_id == Some(pdf_id.clone())
            && active_show.participants["api-agent"].session_id.to_u64() == u64::MAX,
        "Start plan не использовал authoritative identities",
    )?;
    check(&mut checks, "20_start_show_without_frontend_seeds")?;

    let duplicate_group = active_show.group_id.clone();
    let duplicate_show = active_show.participants["api-agent"].show_id.clone();
    let duplicate_target = active_show.target.clone();
    for (request_id, command) in [
        (
            "duplicate-selected",
            UserCommand::StartShowSelected {
                material_id: pdf_id.clone(),
                targets: vec![ShowTarget {
                    agent_id: "api-agent".into(),
                    display_mode: None,
                }],
            },
        ),
        (
            "duplicate-auto",
            UserCommand::StartShow {
                material_id: pdf_id.clone(),
            },
        ),
    ] {
        submit_simple(&api, request_id, command)?;
        let receipt = wait_receipt(&api, request_id, CommandStatus::Accepted)?;
        require(
            receipt.operation.is_none(),
            "duplicate Start создал новую OperationId",
        )?;
    }
    let duplicate = api.snapshot();
    let duplicate = duplicate.active_show.as_ref().expect("duplicate active show");
    require(
        duplicate.group_id == duplicate_group
            && duplicate.participants["api-agent"].show_id == duplicate_show
            && duplicate.target == duplicate_target,
        "duplicate Start изменил GroupId/ShowId/позицию",
    )?;
    check(&mut checks, "20A_duplicate_start_is_idempotent")?;

    // 21: невозможный Start отклоняется Runtime, без optimistic Shown.
    submit_simple(
        &api,
        "start-rejected",
        UserCommand::StartShowSelected {
            material_id: pdf_id.clone(),
            targets: vec![ShowTarget {
                agent_id: "missing-agent".into(),
                display_mode: None,
            }],
        },
    )?;
    let rejected = wait_receipt(&api, "start-rejected", CommandStatus::Rejected)?;
    require(rejected.error.is_some(), "Rejected Start без stable error")?;
    check(&mut checks, "21_rejected_start")?;

    // 22: единые Next/Previous выбирают маршрут в Runtime.
    submit_simple(&api, "next", UserCommand::Next)?;
    wait_receipt(&api, "next", CommandStatus::Accepted)?;
    require(
        wait_until(Duration::from_secs(1), || {
            api.snapshot()
                .active_show
                .as_ref()
                .and_then(|show| show.target.slide)
                == Some(2)
        }),
        "Next не перешёл на страницу 2",
    )?;
    submit_simple(&api, "previous", UserCommand::Previous)?;
    wait_receipt(&api, "previous", CommandStatus::Accepted)?;
    require(
        wait_until(Duration::from_secs(1), || {
            api.snapshot()
                .active_show
                .as_ref()
                .and_then(|show| show.target.slide)
                == Some(1)
        }),
        "Previous не вернул страницу 1",
    )?;
    check(&mut checks, "22_unified_next_previous")?;

    // 23: platform effect имеет identity/deadline и завершается trusted pump.
    let recorded = identities
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    let effect = recorded.last().cloned().expect("scene effect identity");
    require(
        effect.effect_id.to_u64() > 0
            && effect.group_id == active_show.group_id
            && effect.deadline_remaining_ms.is_some(),
        "platform effect identity неполна",
    )?;
    check(&mut checks, "23_platform_effect_identity")?;

    // 24: повторный/stale completion не меняет уже terminal состояние.
    let status_before = api
        .snapshot()
        .active_show
        .as_ref()
        .and_then(|show| show.platform_error.clone());
    api.handle
        .try_submit(AppCommand::Show(ShowCommand::EffectResult(
            PlatformEffectResult {
                id: effect.effect_id.to_u64(),
                generation: effect.generation.to_u64().wrapping_add(1),
                status: EffectStatus::Failed,
                error: Some("stale".into()),
            },
        )))
        .map_err(|error| format!("stale effect: {error:?}"))?;
    std::thread::sleep(Duration::from_millis(50));
    let status_after = api
        .snapshot()
        .active_show
        .as_ref()
        .and_then(|show| show.platform_error.clone());
    require(status_before == status_after, "stale effect изменил terminal state")?;
    check(&mut checks, "24_stale_effect_result")?;

    // P0 participation: все подключённые Agent с show_enabled входят в
    // автоматический Start plan; ручное отключение не затрагивает соединение,
    // другие устройства, RestoreAll и смену материала.
    {
        let mut second = probe_online_agent("api-agent-2", "API Agent 2");
        second.session_id = u64::MAX - 1;
        fleet_tx
            .send(FleetEvent::AgentUpsert(second))
            .map_err(|error| error.to_string())?;
        api.handle.fleet_wake().wake();
        require(
            wait_until(Duration::from_secs(2), || {
                api.handle
                    .snapshot()
                    .fleet
                    .registry
                    .get("api-agent-2")
                    .is_some_and(|agent| agent.state == AgentConnectionState::Online)
            }),
            "второй Agent не появился в registry",
        )?;
        ensure_probe_readiness(&api, &pdf_id, &["api-agent", "api-agent-2"])?;
        submit_simple(&api, "close-for-auto", UserCommand::CloseShow)?;
        wait_receipt(&api, "close-for-auto", CommandStatus::Accepted)?;
        wait_until(Duration::from_secs(2), || {
            api.snapshot().active_show.is_none()
        });
        ensure_probe_readiness(&api, &pdf_id, &["api-agent", "api-agent-2"])?;
        submit_simple(
            &api,
            "auto-start",
            UserCommand::StartShow {
                material_id: pdf_id.clone(),
            },
        )?;
        wait_receipt(&api, "auto-start", CommandStatus::Accepted)?;
        require(
            wait_until(Duration::from_secs(2), || {
                api.snapshot()
                    .active_show
                    .as_ref()
                    .is_some_and(|show| {
                        show.participants.contains_key("api-agent")
                            && show.participants.contains_key("api-agent-2")
                    })
            }),
            "StartShow без targets не включил всех подключённых Agent",
        )?;
        let snapshot = api.snapshot();
        require(
            snapshot
                .participation
                .agents
                .iter()
                .filter(|agent| agent.show_enabled)
                .count()
                >= 2,
            "show_enabled default не true для подключённых Agent",
        )?;
        check(&mut checks, "32_auto_start_all_enabled_agents")?;

        submit_simple(
            &api,
            "disable-second",
            UserCommand::SetAgentShowEnabled {
                agent_id: "api-agent-2".into(),
                enabled: false,
            },
        )?;
        wait_receipt(&api, "disable-second", CommandStatus::Accepted)?;
        require(
            wait_until(Duration::from_secs(2), || {
                let snapshot = api.snapshot();
                snapshot
                    .participation
                    .agents
                    .iter()
                    .find(|agent| agent.agent_id == "api-agent-2")
                    .is_some_and(|agent| !agent.show_enabled && !agent.participating)
                    && snapshot.active_show.as_ref().is_some_and(|show| {
                        show.participants.contains_key("api-agent")
                            && !show.participants.contains_key("api-agent-2")
                    })
            }),
            "ручное отключение не исключило только выбранный Agent",
        )?;
        submit_simple(&api, "next-after-disable", UserCommand::Next)?;
        wait_receipt(&api, "next-after-disable", CommandStatus::Accepted)?;
        submit_simple(&api, "restore-after-disable", UserCommand::RestoreAll)?;
        wait_receipt(&api, "restore-after-disable", CommandStatus::Accepted)?;
        std::thread::sleep(Duration::from_millis(80));
        require(
            api.snapshot()
                .active_show
                .as_ref()
                .is_some_and(|show| !show.participants.contains_key("api-agent-2")),
            "RestoreAll вернул вручную исключённый Agent",
        )?;
        check(&mut checks, "33_disable_isolated_and_restore_all_keeps_exclusion")?;

        submit_simple(
            &api,
            "enable-second",
            UserCommand::SetAgentShowEnabled {
                agent_id: "api-agent-2".into(),
                enabled: true,
            },
        )?;
        wait_receipt(&api, "enable-second", CommandStatus::Accepted)?;
        require(
            wait_until(Duration::from_secs(2), || {
                api.snapshot().active_show.as_ref().is_some_and(|show| {
                    show.participants.contains_key("api-agent-2")
                })
            }),
            "повторное включение не вернуло Agent в активный показ",
        )?;
        check(&mut checks, "34_enable_restores_participant")?;

        submit_simple(
            &api,
            "disable-before-switch",
            UserCommand::SetAgentShowEnabled {
                agent_id: "api-agent-2".into(),
                enabled: false,
            },
        )?;
        wait_receipt(&api, "disable-before-switch", CommandStatus::Accepted)?;
        // Agent #1 из раннего сценария объявлял только PDF capability; для
        // image auto-start обновляем его capability тем же AgentId/session.
        let mut first = probe_online_agent("api-agent", "API Agent");
        first.session_id = u64::MAX;
        fleet_tx
            .send(FleetEvent::AgentUpsert(first))
            .map_err(|error| error.to_string())?;
        api.handle.fleet_wake().wake();
        require(
            wait_until(Duration::from_secs(2), || {
                api.handle.snapshot().fleet.registry.get("api-agent")
                    .is_some_and(|agent| agent.capabilities.image)
            }),
            "image capability не появилась в registry",
        )?;
        ensure_probe_readiness(&api, &image_id, &["api-agent", "api-agent-2"])?;
        submit_simple(
            &api,
            "auto-start-image",
            UserCommand::StartShow {
                material_id: image_id.clone(),
            },
        )?;
        wait_receipt(&api, "auto-start-image", CommandStatus::Accepted)?;
        require(
            wait_until(Duration::from_secs(2), || {
                let snapshot = api.snapshot();
                snapshot.active_show.as_ref().is_some_and(|show| {
                    show.material_id == Some(image_id.clone())
                        && show.participants.contains_key("api-agent")
                        && !show.participants.contains_key("api-agent-2")
                })
            }),
            "смена материала сбросила ручное исключение",
        )?;
        check(&mut checks, "35_material_switch_keeps_exclusion")?;

        // Новый авторизованный Agent с show_enabled подключается к активному
        // auto-показу через существующий recovery route.
        let mut third = probe_online_agent("api-agent-3", "API Agent 3");
        third.session_id = u64::MAX - 2;
        fleet_tx
            .send(FleetEvent::AgentUpsert(third))
            .map_err(|error| error.to_string())?;
        api.handle.fleet_wake().wake();
        require(
            wait_until(Duration::from_secs(2), || {
                api.handle
                    .snapshot()
                    .fleet
                    .registry
                    .get("api-agent-3")
                    .is_some_and(|agent| agent.state == AgentConnectionState::Online)
            }),
            "третий Agent не появился в registry",
        )?;
        update_probe_readiness(&api, &image_id, &["api-agent", "api-agent-2", "api-agent-3"])?;
        require(
            wait_until(Duration::from_secs(2), || {
                api.snapshot().active_show.as_ref().is_some_and(|show| {
                    show.participants.contains_key("api-agent-3")
                })
            }),
            "новый Agent не присоединился к активному auto-показу",
        )?;
        check(&mut checks, "36_late_enabled_agent_joins_active_show")?;

        // Все Agent вручную отключены: StartShow должен использовать
        // standalone playback, а не создавать пустую сетевую группу.
        submit_simple(
            &api,
            "disable-all",
            UserCommand::SetAllAgentsShowEnabled { enabled: false },
        )?;
        wait_receipt(&api, "disable-all", CommandStatus::Accepted)?;
        require(
            api.snapshot()
                .participation
                .agents
                .iter()
                .all(|agent| !agent.show_enabled),
            "SetAllAgentsShowEnabled не отключил все экраны",
        )?;
        submit_simple(&api, "finish-for-local", UserCommand::ForceFinish)?;
        wait_receipt(&api, "finish-for-local", CommandStatus::Accepted)?;
        submit_simple(
            &api,
            "local-reset-off",
            UserCommand::SetLocalPlaybackEnabled { enabled: false },
        )?;
        wait_receipt(&api, "local-reset-off", CommandStatus::Accepted)?;
        wait_playback_idle(&api, &mut effects)?;
        submit_simple(
            &api,
            "local-reset-on",
            UserCommand::SetLocalPlaybackEnabled { enabled: true },
        )?;
        wait_receipt(&api, "local-reset-on", CommandStatus::Accepted)?;
        submit_simple(
            &api,
            "start-all-disabled",
            UserCommand::StartShow {
                material_id: image_id.clone(),
            },
        )?;
        wait_receipt(&api, "start-all-disabled", CommandStatus::Accepted)?;
        let playback = api.snapshot().playback;
        require(
            playback.standalone,
            format!("StartShow со всеми отключёнными Agent не перешёл в local: {playback:?}"),
        )?;
        submit_simple(&api, "close-all-disabled", UserCommand::CloseShow)?;
        wait_receipt(&api, "close-all-disabled", CommandStatus::Accepted)?;
        wait_playback_idle(&api, &mut effects)?;
        check(&mut checks, "38_all_agents_disabled_uses_local")?;

        // Standalone→group не пересоздаёт встроенный decoder/generation;
        // отключение всех Agent и повторное включение также не перезапускает его.
        submit_simple(
            &api,
            "handoff-local-start",
            UserCommand::StartShow {
                material_id: image_id.clone(),
            },
        )?;
        wait_receipt(&api, "handoff-local-start", CommandStatus::Accepted)?;
        let generation = api.snapshot().playback.engine_generation.clone();
        submit_simple(
            &api,
            "handoff-enable-one",
            UserCommand::SetAgentShowEnabled {
                agent_id: "api-agent".into(),
                enabled: true,
            },
        )?;
        wait_receipt(&api, "handoff-enable-one", CommandStatus::Accepted)?;
        require(
            wait_until(Duration::from_secs(3), || {
                effects.pump(32);
                let snapshot = api.snapshot();
                !snapshot.playback.standalone
                    && snapshot.playback.engine_generation == generation
                    && snapshot.active_show.as_ref().is_some_and(|show| {
                        show.participants.contains_key("api-agent")
                    })
            }),
            format!(
                "standalone→group не сохранил generation/LocalRebind: before={} playback={:?} active={:?} effects={:?}",
                generation,
                api.snapshot().playback,
                api.snapshot().active_show,
                identities.lock().unwrap_or_else(|error| error.into_inner()),
            ),
        )?;
        submit_simple(
            &api,
            "handoff-disable-all",
            UserCommand::SetAllAgentsShowEnabled { enabled: false },
        )?;
        wait_receipt(&api, "handoff-disable-all", CommandStatus::Accepted)?;
        let snapshot = api.snapshot();
        require(
            !snapshot.playback.standalone
                && snapshot.playback.engine_generation == generation
                && snapshot
                    .active_show
                    .as_ref()
                    .is_some_and(|show| show.participants.is_empty()),
            "отключение всех Agent остановило или пересоздало operator playback",
        )?;
        submit_simple(
            &api,
            "handoff-reenable-one",
            UserCommand::SetAgentShowEnabled {
                agent_id: "api-agent".into(),
                enabled: true,
            },
        )?;
        wait_receipt(&api, "handoff-reenable-one", CommandStatus::Accepted)?;
        require(
            wait_until(Duration::from_secs(3), || {
                effects.pump(32);
                api.snapshot().active_show.as_ref().is_some_and(|show| {
                    show.participants.contains_key("api-agent")
                }) && api.snapshot().playback.engine_generation == generation
            }),
            "повторное включение Agent не сохранило operator generation",
        )?;
        submit_simple(&api, "handoff-close", UserCommand::CloseShow)?;
        wait_receipt(&api, "handoff-close", CommandStatus::Accepted)?;
        wait_playback_idle(&api, &mut effects)?;
        check(&mut checks, "40_standalone_group_handoff_preserves_engine")?;

        // Неизвестный AgentId не создаёт постоянную policy entry и отклоняется
        // по авторитетному registry/активной истории.
        submit_simple(
            &api,
            "unknown-agent",
            UserCommand::SetAgentShowEnabled {
                agent_id: "forged-agent".into(),
                enabled: false,
            },
        )?;
        let unknown = wait_receipt(&api, "unknown-agent", CommandStatus::Rejected)?;
        require(
            unknown.error.is_some(),
            "неизвестный AgentId отклонён без error",
        )?;
        let participation = api.snapshot().participation;
        require(
            !participation
                .disabled_agent_ids
                .iter()
                .any(|id| id == "forged-agent"),
            "неизвестный AgentId попал в disabled policy",
        )?;
        require(
            !participation
                .agents
                .iter()
                .any(|agent| agent.agent_id == "forged-agent"),
            "неизвестный AgentId попал в participation snapshot",
        )?;
        check(&mut checks, "39_unknown_agent_not_persisted")?;
    }

    // 26: secret input не раскрывается в Debug, snapshot или duplicate history.
    let marker = "api-probe-secret-never-log";
    let secret_json = serde_json::json!({
        "api_version": APPLICATION_API_VERSION,
        "runtime_instance_id": api.runtime_instance_id(),
        "request_id": "secret-settings",
        "command": {
            "type": "vinteo_apply_settings",
            "params": {
                "settings": {
                    "base_url": "http://127.0.0.1:1",
                    "username": "probe",
                    "save_password": false,
                    "insecure": true,
                    "connection_timeout": "1",
                    "request_timeout": "1",
                    "poll_interval": "1",
                    "protocol": "auto"
                },
                "password": marker
            }
        }
    });
    let secret_request: SecretCommandRequest =
        serde_json::from_value(secret_json).map_err(|error| error.to_string())?;
    require(
        !format!("{secret_request:?}").contains(marker),
        "secret раскрыт в Debug",
    )?;
    let secret_receipt = api.submit_secret(secret_request).map_err(|error| error.to_string())?;
    require(secret_receipt.status == CommandStatus::Queued, "secret command не принята")?;
    wait_receipt(&api, "secret-settings", CommandStatus::Accepted)?;
    let snapshot_after_secret = serde_json::to_string(&api.snapshot()).map_err(|error| error.to_string())?;
    require(!snapshot_after_secret.contains(marker), "secret попал в snapshot")?;
    let duplicate_secret: SecretCommandRequest = serde_json::from_value(serde_json::json!({
        "api_version": APPLICATION_API_VERSION,
        "runtime_instance_id": api.runtime_instance_id(),
        "request_id": "secret-settings",
        "command": {
            "type": "vinteo_apply_settings",
            "params": {
                "settings": {
                    "base_url": "http://127.0.0.1:1",
                    "username": "probe",
                    "save_password": false,
                    "insecure": true,
                    "connection_timeout": "1",
                    "request_timeout": "1",
                    "poll_interval": "1",
                    "protocol": "auto"
                },
                "password": marker
            }
        }
    }))
    .map_err(|error| error.to_string())?;
    require(
        api.submit_secret(duplicate_secret)
            .map_err(|error| error.to_string())?
            .command_id
            == secret_receipt.command_id,
        "secret duplicate повторил команду",
    )?;
    check(&mut checks, "26_secret_redaction")?;

    // 27: internal/debug commands отсутствуют во frontend serde contract.
    for command in [
        "diagnostic_hold",
        "test_agent_upsert",
        "effect_result",
        "fleet_attach",
        "local_engine_observation",
        "recovery_raw_write",
    ] {
        let text = format!("{{\"type\":\"{command}\"}}");
        require(
            serde_json::from_str::<UserCommand>(&text).is_err(),
            "internal command попал во frontend enum",
        )?;
    }
    check(&mut checks, "27_frontend_internal_commands_denied")?;

    // Аварийный Reset изолирует Agent, явный Restore получает новый ShowId, а
    // групповой Reset освобождает Operator для следующего Start без Fleet restart.
    submit_simple(&api, "reset-prepare", UserCommand::ForceResetShow)?;
    wait_receipt(&api, "reset-prepare", CommandStatus::Accepted)?;
    require(
        api.snapshot().active_show.is_none(),
        "подготовительный ForceReset не освободил прежнюю группу",
    )?;
    submit_simple(
        &api,
        "reset-enable-second",
        UserCommand::SetAgentShowEnabled {
            agent_id: "api-agent-2".into(),
            enabled: true,
        },
    )?;
    wait_receipt(&api, "reset-enable-second", CommandStatus::Accepted)?;
    ensure_probe_readiness(&api, &image_id, &["api-agent", "api-agent-2"])?;
    submit_simple(
        &api,
        "reset-start",
        UserCommand::StartShow {
            material_id: image_id.clone(),
        },
    )?;
    wait_receipt(&api, "reset-start", CommandStatus::Accepted)?;
    let reset_active = api.snapshot();
    let reset_active = reset_active.active_show.as_ref().expect("reset active show").clone();
    let old_first_show = reset_active.participants["api-agent"].show_id.clone();
    let old_second_show = reset_active.participants["api-agent-2"].show_id.clone();
    submit_simple(
        &api,
        "reset-first-agent",
        UserCommand::ForceResetAgentShow {
            agent_id: "api-agent".into(),
        },
    )?;
    wait_receipt(&api, "reset-first-agent", CommandStatus::Accepted)?;
    let isolated = api.snapshot();
    let isolated_show = isolated.active_show.as_ref().expect("remaining group").clone();
    require(
        !isolated_show.participants.contains_key("api-agent")
            && isolated_show.participants["api-agent-2"].show_id == old_second_show
            && isolated
                .participation
                .agents
                .iter()
                .filter(|agent| agent.agent_id == "api-agent" || agent.agent_id == "api-agent-2")
                .all(|agent| agent.show_enabled),
        "individual Reset затронул второго Agent или show_enabled",
    )?;
    submit_simple(
        &api,
        "reset-restore-first",
        UserCommand::RestoreDevice {
            agent_id: "api-agent".into(),
        },
    )?;
    wait_receipt(&api, "reset-restore-first", CommandStatus::Accepted)?;
    let restored = api.snapshot();
    let restored_show = restored.active_show.as_ref().expect("restored group").clone();
    require(
        restored_show.participants["api-agent"].show_id != old_first_show
            && restored_show.participants["api-agent-2"].show_id == old_second_show,
        "explicit Restore не создал новый ShowId только для сброшенного Agent",
    )?;
    check(&mut checks, "41_individual_reset_isolated_and_explicitly_restored")?;

    fleet_tx
        .send(FleetEvent::AgentOffline {
            agent_id: "api-agent-2".into(),
            session_id: reset_active.participants["api-agent-2"].session_id.to_u64(),
            error: "probe unavailable before group reset".into(),
        })
        .map_err(|error| error.to_string())?;
    api.handle.fleet_wake().wake();
    require(
        wait_until(Duration::from_secs(2), || {
            api.handle.snapshot().fleet.registry.get("api-agent-2").is_some_and(|agent| {
                agent.state != AgentConnectionState::Online
            })
        }),
        "второй Agent не перешёл offline перед group reset",
    )?;
    let fleet_running = api.snapshot().fleet.server_running;
    let material_count = api.snapshot().materials.items.len();
    submit_simple(&api, "reset-whole-show", UserCommand::ForceResetShow)?;
    wait_receipt(&api, "reset-whole-show", CommandStatus::Accepted)?;
    let reset = api.snapshot();
    require(
        reset.active_show.is_none()
            && reset.fleet.server_running == fleet_running
            && reset.materials.items.len() == material_count,
        "group Reset сохранил блокирующую группу или изменил Fleet/materials",
    )?;
    let emergency = reset
        .emergency
        .iter()
        .filter(|item| item.group_id == reset_active.group_id && item.agent_id.is_none())
        .last()
        .cloned()
        .expect("group emergency projection");
    require(!emergency.targets.is_empty(), "group Reset не имеет targets")?;
    submit_simple(
        &api,
        "reset-next-start",
        UserCommand::StartShow {
            material_id: image_id.clone(),
        },
    )?;
    wait_receipt(&api, "reset-next-start", CommandStatus::Accepted)?;
    let restarted_show = api.snapshot();
    let restarted_show = restarted_show.active_show.as_ref().expect("show after reset").clone();
    require(
        restarted_show.group_id != reset_active.group_id
            && restarted_show.participants.contains_key("api-agent")
            && !restarted_show.participants.contains_key("api-agent-2"),
        "Start после ForceReset с недоступным Agent не создал корректную доступную группу",
    )?;
    let restarted_target = restarted_show.target.clone();
    let old_file = presentator_fleet::protocol::FileMeta {
        sha256: reset_active.material_sha256.clone(),
        size: reset_active.material_size.to_u64(),
        name: reset_active.material_name.clone(),
    };
    let mut late_shown = presentator_fleet::protocol::PresentationStatus::idle();
    late_shown.session_id = reset_active.participants["api-agent"].session_id.to_u64();
    late_shown.show_id = old_first_show.to_u64();
    late_shown.phase = presentator_fleet::protocol::PresentationPhase::Shown;
    late_shown.file = Some(old_file);
    late_shown.current_slide = Some(1);
    late_shown.state_seq = u64::MAX - 10;
    late_shown.confirmed = true;
    fleet_tx
        .send(FleetEvent::PresentationState {
            agent_id: "api-agent".into(),
            status: late_shown,
        })
        .map_err(|error| error.to_string())?;
    for target in emergency.targets.iter().filter(|target| target.agent_id != "api-agent-2") {
        let mut ack = presentator_fleet::protocol::PresentationStatus::idle();
        ack.session_id = target.session_id.to_u64();
        ack.operation_id = target.operation_id.to_u64();
        ack.show_id = target.show_id.to_u64();
        ack.state_seq = u64::MAX - 9;
        ack.confirmed = true;
        fleet_tx
            .send(FleetEvent::PresentationState {
                agent_id: target.agent_id.clone(),
                status: ack,
            })
            .map_err(|error| error.to_string())?;
    }
    api.handle.fleet_wake().wake();
    let reset_acked = wait_until(Duration::from_secs(2), || {
        let snapshot = api.snapshot();
        snapshot.emergency.iter().any(|item| {
            item.id == emergency.id
                && item.targets == emergency.targets
                && item.targets.iter().all(|target| target.state != "running")
        })
    });
    if !reset_acked {
        let current = api.snapshot();
        return Err(format!(
            "поздний Reset ACK изменил terminal state: {:?}",
            current.emergency.iter().find(|item| item.id == emergency.id)
        ));
    }
    let after_late = api.snapshot();
    require(
        after_late.active_show.as_ref().is_some_and(|show| {
            show.group_id == restarted_show.group_id && show.target == restarted_target
        }),
        "запоздалый Shown старого ShowId изменил новый показ",
    )?;
    check(&mut checks, "42_group_reset_allows_new_start_and_ignores_stale_events")?;

    // Перед проверкой shutdown освобождаем локальный playback/Show lifecycle:
    // неподтверждённое освобождение не должно маскироваться, но и не должно
    // создаваться искусственно активным probe-показом.
    submit_simple(&api, "close-before-shutdown", UserCommand::CloseShow)?;
    let _ = wait_receipt(&api, "close-before-shutdown", CommandStatus::Accepted);
    for _ in 0..100 {
        effects.pump(32);
        let snapshot = api.snapshot();
        if snapshot.playback.phase == crate::snapshots::PlaybackPhaseDto::Idle
            && snapshot.playback.pending_operations == 0
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    effects.pump(32);

    // 28: Stop request отделён от confirmed stopped и ShutdownReport.
    let stale_request = accepted.clone();
    presentator_application::probe::set_probe_audio_apply_delay(200);
    api.handle
        .try_submit(AppCommand::Audio(
            presentator_application::audio::AudioCommand::Toggle,
        ))
        .map_err(|error| format!("shutdown audio gate: {error:?}"))?;
    drop(subscription_a);
    drop(subscription_b);
    drop(slow);
    let stopping = api.request_shutdown();
    require(stopping.unconfirmed, "shutdown сразу объявлен подтверждённым")?;
    require(
        wait_until(Duration::from_secs(5), || {
            api.handle.done_flag().load(Ordering::SeqCst)
        }),
        "Runtime не подтвердил остановку",
    )?;
    let stopped = api.lifecycle_status();
    require(
        stopped.confirmed_stopped && stopped.shutdown.is_some(),
        "ShutdownReport/confirmed stopped отсутствует",
    )?;
    check(&mut checks, "28_shutdown_confirmed_unconfirmed")?;

    // 19: restart получает новый RuntimeInstanceId; старые identities отклоняются.
    let old_instance = api.runtime_instance_id();
    let old_api = api;
    let restarted = owner
        .start_with(adapter.clone(), || {
            ApplicationHandle::start(
                AppMode::Controller,
                None,
                Arc::new(|| {}),
                dependencies.clone(),
            )
        })
        .map_err(|error| format!("restart: {error}"))?;
    require(
        restarted.runtime_instance_id() != old_instance,
        "restart сохранил прежний RuntimeInstanceId",
    )?;
    let stale = restarted.submit(CommandRequest {
        api_version: APPLICATION_API_VERSION,
        runtime_instance_id: old_instance.clone(),
        request_id: "stale-after-restart".into(),
        frontend_session_id: None,
        client_sequence: None,
        command: UserCommand::Next,
    });
    require(
        stale.as_ref().err().is_some_and(|error| {
            error.code == ApiErrorCode::StaleIdentity
        }),
        "stale RuntimeInstanceId не отклонён",
    )?;
    let old_result = old_api.command_result(CommandResultRequest {
        api_version: APPLICATION_API_VERSION,
        runtime_instance_id: old_instance,
        request_id: stale_request.request_id.clone(),
    });
    require(
        old_result.is_ok(),
        "старый Runtime не вернул явный terminal/unknown результат",
    )?;
    check(&mut checks, "19_restart_and_stale_identities")?;

    // 29: ошибка создания runtime thread видна как StartupFailed, не Running.
    #[cfg(debug_assertions)]
    {
        let failed_handle = ApplicationHandle::test_startup_failure(
            AppMode::Controller,
            None,
            Arc::new(|| {}),
            presentator_application::probe::probe_dependencies(dir),
        );
        let failed_api = ApplicationApi::new(Arc::new(failed_handle), adapter.clone());
        let failed = failed_api.lifecycle_status();
        require(
            failed.lifecycle == RuntimeLifecycleDto::StartupFailed
                && failed.confirmed_stopped,
            "startup failure выдан за работоспособный Runtime",
        )?;
        check(&mut checks, "29_startup_failure")?;
    }
    restarted.request_shutdown();
    require(
        wait_until(Duration::from_secs(5), || {
            restarted.handle.done_flag().load(Ordering::SeqCst)
        }),
        " restarted Runtime не остановился",
    )?;
    let queue_metrics = presentator_diagnostics::queue::snapshots();
    let iteration = queue_metrics
        .iter()
        .find(|metrics| metrics.name == "application.runtime.iteration")
        .cloned()
        .unwrap_or_default();
    let emergency = queue_metrics
        .iter()
        .find(|metrics| metrics.name == "application.runtime.emergency.queue")
        .cloned()
        .unwrap_or_default();
    let journal = presentator_diagnostics::journal::diagnostics();
    Ok(format!(
        "APPLICATION_API_PROBE OK scenarios={} instance={} restart_instance={} json_roundtrip=true start_show=accepted navigation=next_previous event_gaps={} secret_redacted=true shutdown=confirmed startup_failure={} runtime_iteration_p95_us={} emergency_p95_us={} emergency_high_water={} journal_dropped={} journal_errors={}",
        checks.len(),
        old_api.runtime_instance_id(),
        restarted.runtime_instance_id(),
        reconnected_snapshot.metrics.event_gaps,
        if cfg!(debug_assertions) { "checked" } else { "debug_only" },
        iteration.processing_p95_us,
        emergency.emergency_p95_us,
        emergency.high_water,
        journal.dropped_normal + journal.dropped_critical,
        journal.write_errors,
    ))
}

fn wait_playback_idle(
    api: &ApplicationApi,
    effects: &mut TrustedEffectDispatcher,
) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        effects.pump(32);
        if api.snapshot().playback.phase == crate::snapshots::PlaybackPhaseDto::Idle {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Err(format!(
        "local playback не подтвердил Idle: {:?}",
        api.snapshot().playback
    ))
}

fn probe_online_agent(agent_id: &str, name: &str) -> AgentRecord {
    let mut agent = AgentRecord::new(agent_id, name);
    agent.state = AgentConnectionState::Online;
    agent.capabilities.remote_show = true;
    agent.capabilities.file_transfer = true;
    agent.capabilities.pdf = true;
    agent.capabilities.image = true;
    agent.capabilities.remote_show_materials =
        vec![MaterialKind::Pdf, MaterialKind::Image];
    agent.capabilities.slide_sync = true;
    agent
}

fn ensure_probe_readiness(
    api: &ApplicationApi,
    material_id: &JsId,
    agents: &[&str],
) -> Result<(), String> {
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    loop {
        update_probe_readiness(api, material_id, agents)?;
        if wait_until(Duration::from_millis(400), || {
            let snapshot = api.handle.snapshot();
            snapshot.sync.active
                && snapshot.fleet.server_running
                && snapshot.materials.get(material_id.to_u64()).is_some_and(|material| {
                    material.ready() && agents.iter().all(|agent| material.agent_ready(agent))
                })
                && agents.iter().all(|agent_id| {
                    snapshot.fleet.registry.get(*agent_id).is_some_and(|agent| {
                        agent.state == AgentConnectionState::Online
                    })
                })
        }) {
            return Ok(());
        }
        if std::time::Instant::now() >= deadline {
            let snapshot = api.handle.snapshot();
            return Err(format!(
                "probe readiness не применилась для {material_id:?} / {agents:?}: sync={} fleet={} material={:?} agents={:?}",
                snapshot.sync.active,
                snapshot.fleet.server_running,
                snapshot.materials.get(material_id.to_u64()).map(|material| {
                    (
                        material.ready(),
                        agents.iter().map(|agent| (*agent, material.agent_ready(agent))).collect::<Vec<_>>(),
                    )
                }),
                agents.iter().map(|agent_id| {
                    (
                        *agent_id,
                        snapshot.fleet.registry.get(*agent_id).map(|agent| (agent.state, agent.session_id)),
                        snapshot.participation.show_enabled(agent_id),
                    )
                }).collect::<Vec<_>>()
            ));
        }
    }
}

fn update_probe_readiness(
    api: &ApplicationApi,
    material_id: &JsId,
    agents: &[&str],
) -> Result<(), String> {
    let generation = api
        .handle
        .snapshot()
        .materials
        .get(material_id.to_u64())
        .map(|material| material.hash_generation)
        .ok_or_else(|| "probe material generation отсутствует".to_string())?;
    let readiness = agents
        .iter()
        .map(|agent_id| {
            (
                (*agent_id).to_string(),
                presentator_application::material_snapshot::AgentReadiness {
                    ready: true,
                    online: true,
                    known: true,
                    recheck: false,
                    error: None,
                },
            )
        })
        .collect();
    api.handle
        .try_submit_material_result(AppCommand::Material(
            MaterialCommand::UpdateAgentReadiness {
                id: material_id.to_u64(),
                generation,
                agents: readiness,
            },
        ))
        .map(|_| ())
        .map_err(|(error, _)| format!("probe readiness: {}", error.message))
}

fn check(checks: &mut Vec<&'static str>, name: &'static str) -> Result<(), String> {
    checks.push(name);
    Ok(())
}

fn require(condition: bool, message: impl Into<String>) -> Result<(), String> {
    if condition {
        Ok(())
    } else {
        Err(message.into())
    }
}

fn wait_until(timeout: Duration, mut condition: impl FnMut() -> bool) -> bool {
    let started = std::time::Instant::now();
    while started.elapsed() < timeout {
        if condition() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    condition()
}

fn wait_receipt(
    api: &ApplicationApi,
    request_id: &str,
    expected: CommandStatus,
) -> Result<CommandReceipt, String> {
    let mut last = None;
    if wait_until(Duration::from_secs(4), || {
        let receipt = api
            .command_result(CommandResultRequest {
                api_version: APPLICATION_API_VERSION,
                runtime_instance_id: api.runtime_instance_id(),
                request_id: request_id.to_string(),
            })
            .expect("command result request");
        last = Some(receipt.clone());
        receipt.status == expected
    }) {
        return Ok(last.expect("receipt"));
    }
    Err(format!(
        "команда {request_id} не достигла {expected:?}: {last:?}"
    ))
}

fn submit_simple(
    api: &ApplicationApi,
    request_id: &str,
    command: UserCommand,
) -> Result<CommandReceipt, String> {
    let receipt = api
        .submit(CommandRequest {
            api_version: APPLICATION_API_VERSION,
            runtime_instance_id: api.runtime_instance_id(),
            request_id: request_id.to_string(),
            frontend_session_id: None,
            client_sequence: None,
            command,
        })
        .map_err(|error| error.to_string())?;
    if receipt.status != CommandStatus::Queued {
        return Err(format!("команда {request_id} не поставлена: {receipt:?}"));
    }
    Ok(receipt)
}

fn tiny_png() -> &'static [u8] {
    &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0,
        0, 1, 8, 6, 0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 8, 215, 99,
        248, 207, 192, 240, 31, 0, 5, 0, 1, 255, 137, 153, 61, 29, 0, 0, 0, 0, 73, 69, 78,
        68, 174, 66, 96, 130,
    ]
}
