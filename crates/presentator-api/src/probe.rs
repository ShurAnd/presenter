use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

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
    let readiness_generation = api
        .handle
        .snapshot()
        .materials
        .get(pdf_id.to_u64())
        .map(|material| material.hash_generation)
        .expect("pdf generation");
    api.handle
        .try_submit_material_result(AppCommand::Material(
            MaterialCommand::UpdateAgentReadiness {
                id: pdf_id.to_u64(),
                generation: readiness_generation,
                agents: BTreeMap::from([(
                    "api-agent".into(),
                    presentator_application::material_snapshot::AgentReadiness {
                        ready: true,
                        online: true,
                        known: true,
                        recheck: false,
                        error: None,
                    },
                )]),
            },
        ))
        .map_err(|(error, _)| format!("readiness observation: {error:?}"))?;
    let start = api
        .submit(CommandRequest {
            api_version: APPLICATION_API_VERSION,
            runtime_instance_id: api.runtime_instance_id(),
            request_id: "start-show".into(),
            command: UserCommand::StartShow {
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
    effects.pump(16);
    let active = api.snapshot();
    let active_show = active.active_show.as_ref().expect("active show");
    require(
        active_show.material_id == Some(pdf_id.clone())
            && active_show.participants["api-agent"].session_id.to_u64() == u64::MAX,
        "Start plan не использовал authoritative identities",
    )?;
    check(&mut checks, "20_start_show_without_frontend_seeds")?;

    // 21: невозможный Start отклоняется Runtime, без optimistic Shown.
    submit_simple(
        &api,
        "start-rejected",
        UserCommand::StartShow {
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
    Ok(format!(
        "APPLICATION_API_PROBE OK scenarios={} instance={} restart_instance={} json_roundtrip=true start_show=accepted navigation=next_previous event_gaps={} secret_redacted=true shutdown=confirmed startup_failure={}",
        checks.len(),
        old_api.runtime_instance_id(),
        restarted.runtime_instance_id(),
        reconnected_snapshot.metrics.event_gaps,
        if cfg!(debug_assertions) { "checked" } else { "debug_only" }
    ))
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
