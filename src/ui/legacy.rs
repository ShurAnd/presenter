//! Переходный адаптер между egui `App` и прикладным runtime.
//!
//! Здесь сосредоточены только чтение snapshot, публикация наблюдения и приём
//! событий. Доменные решения ShowCoordinator/Fleet не переносятся сюда и не
//! дублируются. Адаптер будет удалён после подключения нового Controller GUI.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use crate::{Item, Status};

use crate::application::commands::{
    AppCommand, CommandReply, RecoveryCommand, ShowCommand,
};
use crate::application::events::ApplicationEvent;
use crate::application::snapshot::RecoveryView;
use crate::fleet::recovery::SavedActiveShow;
use crate::App;

impl App {
    pub(crate) fn recovery_view(&self) -> RecoveryView {
        self.application.snapshot().recovery.clone()
    }

    pub(crate) fn recovery_prompt(&self) -> Option<Arc<SavedActiveShow>> {
        self.recovery_view().prompt
    }

    /// Показ нельзя запускать до решения о восстановлении или исправления
    /// повреждённого файла.
    pub(crate) fn recovery_blocks_show(&self) -> bool {
        self.recovery_prompt().is_some() || self.application.snapshot().recovery_blocks_show()
    }

    /// Компактная диагностика runtime для панели Controller. Показывает, что
    /// прикладной цикл жив, и какие сроки/команды он обработал.
    pub(crate) fn application_runtime_label(&self) -> String {
        let snapshot = self.application.snapshot();
        debug_assert_eq!(snapshot.instance_id, self.application.instance_id());
        let running = snapshot
            .operations
            .iter()
            .rev()
            .find(|operation| {
                operation.state == crate::application::operations::OperationState::Running
            })
            .map(|operation| {
                format!(
                    "#{} [{}] {}{}",
                    operation.id.sequence,
                    operation.kind,
                    operation.label,
                    if operation.message.is_empty() {
                        String::new()
                    } else {
                        format!(": {}", operation.message)
                    }
                )
            })
            .unwrap_or_else(|| "нет".into());
        let store = if snapshot.recovery.write_disabled {
            "запись отключена"
        } else if snapshot.recovery.tracking {
            "состояние отслеживается"
        } else {
            "нет сохранённого состояния"
        };
        let fleet = &snapshot.fleet;
        let effect_list = snapshot
            .show
            .pending_effects
            .iter()
            .map(|effect| {
                format!(
                    "{}:{}:{}:{}",
                    effect.id, effect.kind, effect.generation, effect.status
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let show_operation = snapshot
            .operations
            .iter()
            .rev()
            .find(|operation| operation.kind.starts_with("show_"))
            .map(|operation| {
                format!(
                    "{} {:?}: {}",
                    operation.kind, operation.state, operation.message
                )
            })
            .unwrap_or_else(|| "нет".into());
        let show_state = format!(
            "show rev {} effects [{}] pending={} dispatch_failures={} effect={} op={} platform {}",
            snapshot.show.revision,
            effect_list,
            snapshot.show.pending_confirmations,
            snapshot.show.dispatch_failures,
            snapshot.show.last_effect_status.as_deref().unwrap_or("-"),
            show_operation,
            snapshot.show.platform_error.as_deref().unwrap_or("ok")
        );
        let shutdown = snapshot
            .shutdown
            .as_ref()
            .map(|report| {
                format!(
                    " · shutdown: cancelled {}, backlog {}, flush {}",
                    report.cancelled_commands,
                    report.unflushed_forward_events,
                    report.flush_error.as_deref().unwrap_or("ok")
                )
            })
            .unwrap_or_default();
        format!(
            "Application runtime: {} · rev {} · instance {} · режим {} · {} · операция: {} · fleet attached={} server={} pending={} backpressure={} forwarded={} overflow={}{} · {} · циклов {}, команд {}, наблюдений {}, сроков {}, snapshot {}, gap {}",
            if snapshot.shutting_down { "останов" } else { "работает" },
            snapshot.revision,
            self.application.instance_id() % 1_000_000,
            snapshot.mode.label(),
            store,
            running,
            fleet.attached,
            if fleet.server_address.is_empty() {
                fleet.server_running.to_string()
            } else {
                format!("{} ({})", fleet.server_running, fleet.server_address)
            },
            fleet.pending_forward,
            fleet.backpressure,
            fleet.forwarded_events,
            fleet.event_overflows,
            if fleet.server_error.is_empty() {
                shutdown
            } else {
                format!(" · fleet error: {}{shutdown}", fleet.server_error)
            },
            show_state,
            snapshot.metrics.iterations,
            snapshot.metrics.commands,
            snapshot.metrics.observations,
            snapshot.metrics.deadline_fires,
            snapshot.metrics.snapshots,
            snapshot.metrics.event_gaps
        )
    }

    pub(crate) fn recovery_finish_pending(&self) -> bool {
        self.recovery_view().finish_pending
    }

    pub(crate) fn recovery_set_enabled(&self, enabled: bool) {
        self.note_application_reply(self.application.submit(AppCommand::Recovery(
            RecoveryCommand::SetEnabled(enabled),
        )));
    }

    pub(crate) fn recovery_set_finish_pending(&self, pending: bool) {
        self.note_application_reply(self.application.submit(AppCommand::Recovery(
            RecoveryCommand::SetFinishPending(pending),
        )));
    }

    pub(crate) fn recovery_set_material_hint(&self, source: Option<String>, item_id: Option<u64>) {
        self.note_application_reply(self.application.submit(AppCommand::Recovery(
            RecoveryCommand::SetMaterialHint { source, item_id },
        )));
    }

    pub(crate) fn recovery_set_chairman_hint(&self, chairman: Option<String>) {
        self.note_application_reply(self.application.submit(AppCommand::Recovery(
            RecoveryCommand::SetChairmanHint(chairman),
        )));
    }

    pub(crate) fn recovery_set_source_error(&self, error: Option<String>) {
        self.note_application_reply(self.application.submit(AppCommand::Recovery(
            RecoveryCommand::SetSourceError(error),
        )));
    }

    pub(crate) fn recovery_cancel_pending(&self) {
        self.note_application_reply(self.application.submit(AppCommand::Recovery(
            RecoveryCommand::CancelPending,
        )));
    }

    pub(crate) fn submit_show(&mut self, command: ShowCommand) -> CommandReply {
        let source = match &command {
            ShowCommand::Start { .. } => "start",
            ShowCommand::Close { .. } | ShowCommand::ForceFinish { .. } => "close",
            ShowCommand::LocalOperatorClick { .. } => "operator_click",
            ShowCommand::LocalNativeObservation { .. } => "local_native_observation",
            ShowCommand::LocalEngine(_) => "local_engine_observation",
            ShowCommand::Next | ShowCommand::Previous | ShowCommand::GoToSlide(_) => {
                "navigation"
            }
            _ => "show_command",
        };
        let reply = self.application.submit(AppCommand::Show(command));
        self.note_application_reply(reply.clone());
        // ShowSnapshot в App — только адаптер. После принятой команды runtime
        // уже опубликовал revision; сразу подтягиваем её, иначе последующий
        // operator_runtime_follow_group может использовать старую цель и
        // отправить локальный PowerPoint назад.
        if matches!(
            &reply,
            CommandReply::Accepted { .. } | CommandReply::ShowAccepted { .. }
        ) {
            let snapshot = self.application.snapshot();
            if self.show.revision != snapshot.show.revision {
                self.show = snapshot.show.clone();
                crate::jlog!(
                    "[Application] SHOW_SNAPSHOT_SYNC source={} revision={} target={:?}",
                    source,
                    snapshot.show.revision,
                    snapshot.show.active().map(|active| active.target_slide)
                );
            }
        }
        reply
    }

    pub(crate) fn note_application_reply(&self, reply: CommandReply) {
        match reply {
            CommandReply::Accepted { operation: Some(id) } => {
                crate::jlog!("[Application] accepted operation={:?}", id);
            }
            CommandReply::Rejected(error) => {
                crate::jlog!(
                    "[Application] command rejected code={} message={}",
                    error.code,
                    error.message
                );
            }
            _ => {}
        }
    }

    /// Забрать решение оператора у runtime. Возвращает `None`, если ожидания
    /// уже нет. Тяжёлое восстановление группы выполняет legacy-адаптер ниже.
    pub(crate) fn recovery_take_prompt(&self) -> Option<Arc<SavedActiveShow>> {
        match self
            .application
            .submit(AppCommand::Recovery(RecoveryCommand::TakePrompt))
        {
            CommandReply::Prompt { saved, finish_pending } => {
                if finish_pending {
                    crate::jlog!("[Application] prompt taken while finish pending");
                }
                saved
            }
            CommandReply::Rejected(error) => {
                crate::jlog!(
                    "[Application] TakePrompt отклонён ({}): {}",
                    error.code,
                    error.message
                );
                None
            }
            other => {
                crate::jlog!("[Application] Неожиданный ответ TakePrompt: {other:?}");
                None
            }
        }
    }

    /// Обработать события прикладного runtime. Вызывается из GUI, но только
    /// как адаптер: сроки и запись уже выполнены потоком runtime.
    pub(crate) fn application_pump(&mut self) {
        // Registry — read-only snapshot application runtime. GUI никогда не
        // изменяет его напрямую.
        let snapshot = self.application.snapshot();
        if !Arc::ptr_eq(&self.fleet.registry, &snapshot.fleet.registry) {
            self.fleet.registry = snapshot.fleet.registry.clone();
        }
        if self.show.revision != snapshot.show.revision {
            self.show = snapshot.show.clone();
        }
        self.apply_material_snapshot(&snapshot);
        if self.preview_selected != snapshot.preview.selected_material {
            self.preview_selected = snapshot.preview.selected_material;
        }
        self.vinteo.apply_snapshot(&snapshot.vinteo);
        self.apply_scene_projection(&snapshot.scene);
        self.offline.warnings = snapshot.offline_export.warnings.clone();
        if let Some(progress) = &snapshot.offline_export.progress {
            self.offline.status = format!(
                "Экспорт: {} · {}/{} · {} байт · {}",
                progress.phase, progress.done, progress.total, progress.bytes, progress.message
            );
        }
        if let Some(summary) = &snapshot.offline_export.summary {
            self.offline.status = format!(
                "Пакет готов: {} · {} материалов, {} объектов, {} Raster-слайдов · {} байт",
                summary.path.display(),
                summary.materials,
                summary.objects,
                summary.raster_slides,
                summary.bytes
            );
        }
        if let Some(error) = &snapshot.offline_export.error {
            if self.offline.error.as_ref() != Some(error) {
                self.offline.error = Some(error.clone());
            }
        }
        if snapshot.audio.removal_revision != self.player.applied_audio_removal {
            let applied = self.player.applied_audio_removal;
            for (revision, paths) in snapshot
                .audio
                .removal_batches
                .iter()
                .filter(|(revision, _)| *revision > applied)
            {
                for path in paths {
                    // Удаляем только файлы рабочего каталога программы.
                    if path.starts_with(&self.work_dir) {
                        let _ = std::fs::remove_file(path);
                    }
                }
                self.player.applied_audio_removal =
                    self.player.applied_audio_removal.max(*revision);
            }
            // Если журнал был переполнен, старые пакеты не удаляются
            // автоматически: отсутствие файла в рабочем каталоге безопаснее
            // ошибочного удаления.
            self.player.applied_audio_removal =
                self.player.applied_audio_removal.max(snapshot.audio.removal_revision);
        }
        if let Some(message) = &snapshot.audio.message {
            if self.ui.status != *message {
                self.ui.status = message.clone();
            }
        }
        let ppt_closing = self.ppt.closing.is_some();
        if ppt_closing != self.ppt_closing_reported
            && self
                .application
                .try_submit(AppCommand::Show(ShowCommand::SetLocalEngineState {
                    ppt_closing,
                }))
                .is_ok()
        {
            self.ppt_closing_reported = ppt_closing;
        }
        self.poll_pending_show_start();
        self.operator_runtime_poll_pending_local_click();
        self.apply_platform_effects();
        self.apply_material_effects();
        self.flush_effect_results();
        self.flush_material_commands();
        self.flush_pending_material_hashes();
        for event in self.application.drain_events(64) {
            match event {
                ApplicationEvent::StateChanged { revision } => {
                    // Уведомление не является источником истины: snapshot уже
                    // содержит эту ревизию. Читаем поле, чтобы диагностика не
                    // выдавала событие за отдельное состояние.
                    let _ = revision;
                }
                ApplicationEvent::CommandRejected { command, code, message } => {
                    self.ui.status = format!(
                        "Прикладная команда #{} отклонена ({code}): {message}",
                        command.0
                    );
                }
                ApplicationEvent::OperationFinished { id, outcome } => {
                    crate::jlog!(
                        "[Application] operation={:?} outcome={:?}",
                        id,
                        outcome
                    );
                }
                ApplicationEvent::EventGap => {
                    crate::jlog!("[Application] EVENT_GAP snapshot_authoritative");
                }
                ApplicationEvent::RuntimeStopped => {
                    let snapshot = self.application.snapshot();
                    if let Some(report) = &snapshot.shutdown {
                        crate::jlog!(
                            "[Application] runtime stopped cancelled={} backlog={} flush={:?}",
                            report.cancelled_commands,
                            report.unflushed_forward_events,
                            report.flush_error
                        );
                    } else {
                        crate::jlog!("[Application] runtime stopped without shutdown report");
                    }
                }
            }
        }
    }

    /// Pending Start не выполняет локальные действия до фактического
    /// подтверждения команды. CommandId не повторяется. Перед post-commit
    /// действиями проверяется, что группа, материал и поколение Controller
    /// всё ещё те же: поздний результат старого Start не открывает материал
    /// нового показа.
    fn poll_pending_show_start(&mut self) {
        let Some(pending) = self.pending_show_start.clone() else {
            return;
        };
        match self.application.command_result(pending.command) {
            Some(CommandReply::ShowAccepted {
                dispatch,
                revision,
                ..
            }) => {
                // Результат уже записан в журнал, но GUI обязан дождаться
                // snapshot не ниже указанной ревизии. Это не повторяет Start.
                if self.application.snapshot().revision < revision {
                    return;
                }
                self.pending_show_start = None;
                if let Err(reason) = self.pending_start_is_current(&pending) {
                    self.ui.status = format!(
                        "Поздний результат запуска группы {} проигнорирован: {reason}",
                        pending.context.group_id
                    );
                    crate::jlog!(
                        "[FleetController] STALE_PENDING_START group={} command={:?} reason={reason}",
                        pending.context.group_id,
                        pending.command
                    );
                    return;
                }
                self.apply_show_start_committed(&pending.context, dispatch);
            }
            Some(CommandReply::Accepted { .. }) => {
                self.pending_show_start = None;
                if let Err(reason) = self.pending_start_is_current(&pending) {
                    self.ui.status = format!(
                        "Поздний результат запуска группы {} проигнорирован: {reason}",
                        pending.context.group_id
                    );
                    return;
                }
                self.apply_show_start_committed(
                    &pending.context,
                    crate::application::commands::ShowDispatch::default(),
                );
            }
            Some(CommandReply::Rejected(error)) => {
                self.pending_show_start = None;
                self.ui.status = format!("Запуск отменён: {}", error.message);
            }
            Some(CommandReply::Cancelled { .. }) => {
                self.pending_show_start = None;
                self.ui.status =
                    "Запуск отменён до исполнения (shutdown); локальные действия не выполнялись"
                        .into();
            }
            Some(_) | None => {}
        }
    }

    /// Проверка identity отложенного запуска по авторитетному snapshot.
    fn pending_start_is_current(
        &self,
        pending: &crate::ui::controller::fleet::PendingShowStart,
    ) -> Result<(), String> {
        let snapshot = self.application.snapshot();
        if snapshot.fleet.generation != pending.context.controller_generation {
            return Err(format!(
                "сменилось поколение Controller {} → {}",
                pending.context.controller_generation, snapshot.fleet.generation
            ));
        }
        let Some(active) = snapshot.show.active() else {
            return Err("показ уже закрыт или заменён".into());
        };
        if active.group_id != pending.context.group_id {
            return Err(format!(
                "активна другая группа {}",
                active.group_id
            ));
        }
        if !active
            .material
            .sha256
            .eq_ignore_ascii_case(&pending.context.file.sha256)
        {
            return Err("активен другой материал".into());
        }
        if active.closing {
            return Err("показ уже закрывается".into());
        }
        Ok(())
    }

    /// Наблюдение о показе. Строится только по запросу runtime, а не каждый
    /// кадр; показываемое состояние не является подтверждением Agent.
    /// Исполнить типизированные платформенные эффекты runtime на UI-потоке.
    /// Отправка эффекта не считается исполнением: результат возвращается
    /// отдельной командой, а поздний/устаревший результат отбрасывается runtime.
    fn apply_platform_effects(&mut self) {
        use crate::application::effects::{EffectStatus, PlatformEffect};
        use crate::ui::controller::runtime::{CloseEffectOutcome, LocalControlOutcome};

        const MAX_EFFECT_RESULTS: usize = 64;
        let snapshot = self.application.snapshot();
        let controller_generation = snapshot.fleet.generation;
        let shutting_down = snapshot.shutting_down;
        let (current_group, current_material) = self
            .show
            .active()
            .map(|active| (active.group_id, active.material.sha256.clone()))
            .unwrap_or((0, String::new()));
        let now = Instant::now();
        for effect in self.application.drain_platform_effects(32) {
            let id = effect.id();
            let generation = effect.generation();
            let expires_at = effect.expires_at();
            let stale_reason = if shutting_down {
                Some("runtime завершается")
            } else if generation != controller_generation {
                Some("поколение Controller изменилось")
            } else if now >= expires_at {
                Some("deadline эффекта истёк")
            } else {
                None
            };
            let (status, error) = match effect {
                PlatformEffect::LocalOpen {
                    id: _,
                    generation,
                    group_id,
                    material_id,
                    material_sha256,
                    size,
                    name,
                    kind,
                    source,
                    total_hint,
                    standalone,
                    target_slide,
                    target_click,
                    expires_at: _,
                } => {
                    if self.application.take_effect_cancelled(id) {
                        self.operator_runtime_note_open_not_created(
                            generation,
                            group_id,
                            &material_sha256,
                            kind,
                        );
                        (
                            EffectStatus::Cancelled,
                            Some("local open effect отменён прикладным lifecycle".into()),
                        )
                    } else if shutting_down || now >= expires_at {
                        self.operator_runtime_note_open_not_created(
                            generation,
                            group_id,
                            &material_sha256,
                            kind,
                        );
                        (
                            EffectStatus::Cancelled,
                            Some("local open effect не исполнен: deadline/shutdown".into()),
                        )
                    } else {
                        match self.operator_runtime_open_effect(
                            generation,
                            group_id,
                            material_id,
                            material_sha256,
                            size,
                            name,
                            kind,
                            source,
                            total_hint,
                            standalone,
                            target_slide,
                            target_click,
                        ) {
                            Ok(()) => (EffectStatus::Dispatched, None),
                            Err(error) => (EffectStatus::Failed, Some(error)),
                        }
                    }
                }
                PlatformEffect::LocalStep {
                    generation,
                    group_id,
                    material_sha256,
                    kind,
                    action,
                    ..
                } => {
                    if self.application.take_effect_cancelled(id)
                        || shutting_down
                        || now >= expires_at
                    {
                        (
                            EffectStatus::Cancelled,
                            Some("local step не исполнен: deadline/shutdown".into()),
                        )
                    } else if !self
                        .operator_runtime_matches_engine(generation, group_id, &material_sha256)
                    {
                        (
                            EffectStatus::Cancelled,
                            Some("local step относится к другому движку".into()),
                        )
                    } else if matches!(
                        action,
                        crate::application::playback::PlaybackNavAction::GoTo(_)
                            | crate::application::playback::PlaybackNavAction::GoToLastViewed(_)
                            | crate::application::playback::PlaybackNavAction::ActivateTrigger
                            | crate::application::playback::PlaybackNavAction::MediaControl(_)
                    ) {
                        (
                            EffectStatus::Failed,
                            Some("Legacy standalone не исполняет этот typed action".into()),
                        )
                    } else {
                        let direction = match action {
                            crate::application::playback::PlaybackNavAction::Next => 1,
                            crate::application::playback::PlaybackNavAction::Previous => -1,
                            crate::application::playback::PlaybackNavAction::GoTo(_)
                            | crate::application::playback::PlaybackNavAction::GoToLastViewed(_) => {
                                unreachable!("GoTo handled above")
                            }
                            crate::application::playback::PlaybackNavAction::ActivateTrigger => {
                                unreachable!("trigger handled above")
                            }
                            crate::application::playback::PlaybackNavAction::MediaControl(_) => {
                                unreachable!("media handled above")
                            }
                        };
                        let accepted = if kind == crate::core::material::MaterialKind::PowerPoint {
                            let action = match action {
                                crate::application::playback::PlaybackNavAction::Next => {
                                    crate::engines::powerpoint::NavAction::Next
                                }
                                crate::application::playback::PlaybackNavAction::Previous => {
                                    crate::engines::powerpoint::NavAction::Previous
                                }
                                crate::application::playback::PlaybackNavAction::GoTo(_)
                            | crate::application::playback::PlaybackNavAction::GoToLastViewed(_) => {
                                    unreachable!("GoTo handled above")
                                }
                                crate::application::playback::PlaybackNavAction::ActivateTrigger => {
                                    unreachable!("trigger handled above")
                                }
                                crate::application::playback::PlaybackNavAction::MediaControl(_) => {
                                    unreachable!("media handled above")
                                }
                            };
                            self.operator_runtime_native_action_tracked(action, Some(id))
                        } else {
                            self.operator_runtime_standalone_nav_tracked(direction, Some(id))
                        };
                        if accepted {
                            (EffectStatus::Dispatched, None)
                        } else {
                            (
                                EffectStatus::Failed,
                                Some("локальный шаг отклонён adapter'ом".into()),
                            )
                        }
                    }
                }
                PlatformEffect::LocalMediaControl { .. } => (
                    EffectStatus::Failed,
                    Some("Legacy standalone не исполняет OOXML embedded media action".into()),
                ),
                PlatformEffect::LocalRebind {
                    generation,
                    from_group_id,
                    group_id,
                    material_sha256,
                    standalone,
                    ..
                } => {
                    if self.operator_runtime_rebind(
                        generation,
                        from_group_id,
                        group_id,
                        &material_sha256,
                        standalone,
                    ) {
                        (EffectStatus::Completed, None)
                    } else {
                        (
                            EffectStatus::Cancelled,
                            Some("rebind относится к другому локальному движку".into()),
                        )
                    }
                }
                PlatformEffect::LocalVideoControl {
                    generation,
                    group_id,
                    material_sha256,
                    control,
                    ..
                } => {
                    if self.application.take_effect_cancelled(id)
                        || shutting_down
                        || now >= expires_at
                    {
                        (
                            EffectStatus::Cancelled,
                            Some("local video control не исполнен: deadline/shutdown".into()),
                        )
                    } else if !self
                        .operator_runtime_matches_engine(generation, group_id, &material_sha256)
                    {
                        (
                            EffectStatus::Cancelled,
                            Some("local video control относится к другому движку".into()),
                        )
                    } else {
                        match self.operator_runtime_video_control_tracked(control, Some(id)) {
                            LocalControlOutcome::Pending => (EffectStatus::Dispatched, None),
                            LocalControlOutcome::Completed => (EffectStatus::Completed, None),
                            LocalControlOutcome::Failed(reason) => (EffectStatus::Failed, Some(reason)),
                            LocalControlOutcome::Unconfirmed(reason) => {
                                (EffectStatus::Unconfirmed, Some(reason))
                            }
                            LocalControlOutcome::NotApplicable(reason) => {
                                (EffectStatus::Cancelled, Some(reason))
                            }
                        }
                    }
                }
                PlatformEffect::LocalClose {
                    generation,
                    group_id,
                    material_sha256,
                    kind,
                    reason,
                    ..
                } => {
                    // Адресное освобождение ресурса выполняется даже при
                    // shutdown/смене поколения Controller.
                    let outcome = self.operator_runtime_close_effect(
                        generation,
                        group_id,
                        &material_sha256,
                        kind,
                        &reason,
                    );
                    match outcome {
                        CloseEffectOutcome::Started => (EffectStatus::Dispatched, None),
                        CloseEffectOutcome::AlreadyReleased | CloseEffectOutcome::NeverCreated => {
                            // Ресурса этого поколения гарантированно нет:
                            // адресный terminal позволит runtime освободить
                            // closing без ожидания чужого Idle.
                            self.operator_runtime_queue_release_terminal(
                                group_id,
                                &material_sha256,
                                generation,
                                kind,
                                crate::application::playback::PlaybackPhase::Idle,
                            );
                            (EffectStatus::Completed, None)
                        }
                        CloseEffectOutcome::Unknown => (
                            EffectStatus::Unconfirmed,
                            Some(
                                "состояние локального ресурса неизвестно: освобождение не подтверждено"
                                    .into(),
                            ),
                        ),
                    }
                }
                // Close относится к конкретной группе и обязан освободить её
                // локальный ресурс даже после смены поколения или появления
                // новой группы. Это адресное освобождение retired-ресурса.
                PlatformEffect::CloseLocalGroup {
                    group_id,
                    material_sha256,
                    ..
                } => {
                    self.operator_runtime_close_for_group(group_id, &material_sha256);
                    (EffectStatus::Dispatched, None)
                }
                PlatformEffect::VideoControl {
                    group_id,
                    material_sha256,
                    control,
                    ..
                } => {
                    if let Some(reason) = stale_reason {
                        (
                            EffectStatus::Cancelled,
                            Some(format!("video effect не исполнен: {reason}")),
                        )
                    } else if group_id != current_group
                        || !material_sha256.eq_ignore_ascii_case(&current_material)
                    {
                        (
                            EffectStatus::Cancelled,
                            Some("video effect относится к другому показу".into()),
                        )
                    } else if !self
                        .operator_runtime_video_matches(group_id, &material_sha256)
                    {
                        // Snapshot мог уже переключиться, а локальный движок —
                        // ещё нет (или наоборот). Управляем только фактически
                        // открытым и совпадающим движком.
                        (
                            EffectStatus::Cancelled,
                            Some(
                                "video effect не совпал с фактическим локальным движком"
                                    .into(),
                            ),
                        )
                    } else {
                        self.operator_runtime_video_control(control);
                        (EffectStatus::Dispatched, None)
                    }
                }
                PlatformEffect::RasterRecheck {
                    group_id,
                    material_sha256,
                    agent_id,
                    slide,
                    ..
                } => {
                    if let Some(reason) = stale_reason {
                        (
                            EffectStatus::Cancelled,
                            Some(format!("raster effect не исполнен: {reason}")),
                        )
                    } else if group_id == current_group
                        && material_sha256.eq_ignore_ascii_case(&current_material)
                    {
                        self.recheck_active_raster(&agent_id, slide);
                        (EffectStatus::Dispatched, None)
                    } else {
                        (
                            EffectStatus::Cancelled,
                            Some("raster effect относится к другому материалу".into()),
                        )
                    }
                }
                PlatformEffect::SceneMaterialStarted {
                    group_id,
                    material_sha256,
                    ..
                } => {
                    // Прикладную сцену уже обработал SceneService по результату
                    // Start. Legacy-эффект не является владельцем RemoteScene.
                    if let Some(reason) = stale_reason {
                        (
                            EffectStatus::Cancelled,
                            Some(format!("scene effect не исполнен: {reason}")),
                        )
                    } else if group_id == current_group
                        && material_sha256.eq_ignore_ascii_case(&current_material)
                    {
                        (EffectStatus::Completed, None)
                    } else {
                        (
                            EffectStatus::Cancelled,
                            Some("scene effect относится к другой группе/материалу".into()),
                        )
                    }
                }
            };
            let result = crate::application::effects::PlatformEffectResult {
                id,
                generation,
                status,
                error,
            };
            if self.pending_effect_results.len() >= MAX_EFFECT_RESULTS {
                // Не блокируем UI. Runtime по deadline пометит эффект
                // unconfirmed, поэтому потеря не выдаётся за завершение.
                self.ui.status =
                    "Очередь подтверждений эффектов заполнена; ожидается reconciliation".into();
                crate::jlog!(
                    "[Application] effect result queue full id={id} status={}",
                    status.label()
                );
            } else {
                self.pending_effect_results.push_back(result);
            }
        }
    }

    fn flush_effect_results(&mut self) {
        while let Some(result) = self.pending_effect_results.front().cloned() {
            match self.application.try_submit(AppCommand::Show(ShowCommand::EffectResult(result))) {
                Ok(_) => {
                    self.pending_effect_results.pop_front();
                }
                Err(error) if error.code == "runtime_busy" => {
                    // Повторим на следующем pump, не повторяя сам effect.
                    break;
                }
                Err(error) => {
                    crate::jlog!(
                        "[Application] effect result delivery failed code={} message={}",
                        error.code,
                        error.message
                    );
                    self.pending_effect_results.clear();
                    break;
                }
            }
        }
    }

    /// Обновить GUI-проекцию авторитетного MaterialSnapshot/EventSnapshot.
    /// `Session.items` остаётся только представлением для существующего egui.
    pub(crate) fn apply_material_snapshot(
        &mut self,
        snapshot: &crate::application::snapshot::ApplicationSnapshot,
    ) {
        let materials_changed =
            self.material_snapshot.revision != snapshot.materials.revision;
        self.material_snapshot = snapshot.materials.clone();
        self.event_snapshot = snapshot.event.clone();
        self.session.dirty = snapshot.event.dirty;
        if !materials_changed {
            return;
        }
        self.session.items = snapshot
            .materials
            .materials
            .iter()
            .map(item_from_material)
            .collect();
        self.session.next_id = self
            .material_snapshot
            .materials
            .iter()
            .map(|material| material.id)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        let alive: std::collections::HashSet<u64> = self
            .material_snapshot
            .materials
            .iter()
            .map(|material| material.id)
            .collect();
        self.material_prep_workers
            .retain(|_, (id, _)| alive.contains(id));
        self.material_hash_requests
            .retain(|_, (id, _)| alive.contains(id));
        self.pending_material_hashes
            .retain(|(id, _, _)| alive.contains(id));
    }

    /// Исполнить material effects существующими platform workers. Это adapter:
    /// решение о подготовке, identity и наборе синхронизации уже принято
    /// application runtime.
    fn apply_material_effects(&mut self) {
        use crate::application::material_runtime::MaterialEffect;

        for effect in self.application.drain_material_effects(32) {
            match effect {
                MaterialEffect::PrepareMaterial {
                    id,
                    generation,
                    worker_token,
                    path,
                } => {
                    if self.material_snapshot.get(id).is_none() {
                        continue;
                    }
                    if self
                        .material_snapshot
                        .get(id)
                        .is_some_and(|material| {
                            material.kind == crate::core::material::MaterialKind::PowerPoint
                        })
                    {
                        // Сохраняем прежнюю подготовку COM без запуска второго
                        // PowerPoint-показа.
                        self.ppt.host.prewarm();
                    }
                    self.material_prep_workers
                        .insert(worker_token, (id, generation));
                    let ctx = self.ctx.clone();
                    self.render.engine.prepare(
                        worker_token,
                        path,
                        self.bus.tx.clone(),
                        move || ctx.request_repaint(),
                    );
                }
                MaterialEffect::HashMaterial {
                    id,
                    generation,
                    path,
                } => {
                    self.start_material_hash(id, generation, path);
                }
            }
        }
    }

    fn start_material_hash(&mut self, id: u64, generation: u64, path: PathBuf) {
        use crate::application::material_runtime::MaterialCommand;

        if let Some(identity) = self.material_identity.get(id, &path) {
            self.queue_material_command(MaterialCommand::IdentityReady {
                id,
                generation,
                sha256: identity.sha256,
                size: identity.size,
            });
            return;
        }
        if let Some(request_id) = self
            .material_identity
            .request_tracked(&mut self.preview_worker, id, &path)
        {
            self.material_hash_requests
                .insert(request_id, (id, generation));
        } else {
            self.pending_material_hashes.push_back((id, generation, path));
        }
    }

    pub(crate) fn flush_pending_material_hashes(&mut self) {
        use crate::application::material_runtime::MaterialCommand;

        let mut remaining = std::collections::VecDeque::new();
        while let Some((id, generation, path)) = self.pending_material_hashes.pop_front() {
            if let Some(identity) = self.material_identity.get(id, &path) {
                self.queue_material_command(MaterialCommand::IdentityReady {
                    id,
                    generation,
                    sha256: identity.sha256,
                    size: identity.size,
                });
                continue;
            }
            if let Some(request_id) = self
                .material_identity
                .request_tracked(&mut self.preview_worker, id, &path)
            {
                self.material_hash_requests
                    .insert(request_id, (id, generation));
                continue;
            }
            remaining.push_back((id, generation, path));
            break;
        }
        while let Some(item) = self.pending_material_hashes.pop_front() {
            remaining.push_back(item);
        }
        self.pending_material_hashes = remaining;
    }

    pub(crate) fn queue_material_command(&mut self, command: crate::application::material_runtime::MaterialCommand) {
        const MATERIAL_RESULT_QUEUE_CAPACITY: usize = 64;
        /// Terminal-результаты не вытесняются progress/state-обновлениями.
        /// Дополнительный резерв ограничен, поэтому очередь остаётся bounded.
        const MATERIAL_TERMINAL_RESERVE: usize = 32;
        const MATERIAL_RESULT_QUEUE_HARD_CAPACITY: usize =
            MATERIAL_RESULT_QUEUE_CAPACITY + MATERIAL_TERMINAL_RESERVE;
        let command = AppCommand::Material(command);
        match self.application.try_submit_material_result(command) {
            Ok(_) => {}
            Err((error, command)) if error.code == "runtime_busy" => {
                let key = material_command_key(&command);
                if self.pending_material_commands.len() >= MATERIAL_RESULT_QUEUE_CAPACITY {
                    // Для одного MaterialId+вида+generation актуален только
                    // последний observation. Coalescing не перезапускает worker
                    // и не смешивает поколения.
                    if let Some(key) = key {
                        let same_key = self
                            .pending_material_commands
                            .iter()
                            .position(|queued| material_command_key(queued) == Some(key));
                        if let Some(index) = same_key {
                            if let Some(slot) = self.pending_material_commands.get_mut(index) {
                                *slot = command;
                            }
                            crate::jlog!(
                                "[Application] material result queue coalesced id={} kind={} generation={}",
                                key.0,
                                key.1,
                                key.2
                            );
                            return;
                        }
                    }
                    let incoming_terminal = key.is_some_and(|key| material_command_is_terminal(key.1));
                    if incoming_terminal {
                        // Сначала освобождаем место за счёт устаревшего
                        // progress/state-обновления, а не terminal-результата.
                        let progress_index = self
                            .pending_material_commands
                            .iter()
                            .position(|queued| {
                                material_command_key(queued)
                                    .is_none_or(|key| !material_command_is_terminal(key.1))
                            });
                        if let Some(index) = progress_index {
                            let dropped = self.pending_material_commands.remove(index);
                            if let Some(key) = dropped.as_ref().and_then(material_command_key) {
                                crate::jlog!(
                                    "[Application] material progress evicted for terminal id={} kind={} generation={}",
                                    key.0,
                                    key.1,
                                    key.2
                                );
                            }
                        } else if self.pending_material_commands.len()
                            >= MATERIAL_RESULT_QUEUE_HARD_CAPACITY
                        {
                            if let Some(key) = key {
                                crate::jlog!(
                                    "[Application] material terminal result delivery failed id={} kind={} generation={} reason=queue_full",
                                    key.0,
                                    key.1,
                                    key.2
                                );
                            }
                            return;
                        } else {
                            crate::jlog!(
                                "[Application] material terminal result reserved slot queue={}",
                                self.pending_material_commands.len() + 1
                            );
                        }
                    } else {
                        // Progress/state-обновление не должно вытеснять terminal.
                        let progress_index = self
                            .pending_material_commands
                            .iter()
                            .position(|queued| {
                                material_command_key(queued)
                                    .is_none_or(|key| !material_command_is_terminal(key.1))
                            });
                        match progress_index {
                            Some(index) => {
                                self.pending_material_commands.remove(index);
                            }
                            None => {
                                if let Some(key) = key {
                                    crate::jlog!(
                                        "[Application] material progress dropped id={} kind={} generation={} reason=terminal_backlog",
                                        key.0,
                                        key.1,
                                        key.2
                                    );
                                }
                                return;
                            }
                        }
                    }
                }
                self.pending_material_commands.push_back(command);
            }
            Err((error, _)) => {
                crate::jlog!(
                    "[Application] material command delivery failed code={} message={}",
                    error.code,
                    error.message
                );
            }
        }
    }

    pub(crate) fn refresh_material_snapshot_from_runtime(&mut self) {
        let snapshot = self.application.snapshot();
        self.apply_material_snapshot(&snapshot);
    }

    fn flush_material_commands(&mut self) {
        while let Some(command) = self.pending_material_commands.pop_front() {
            match self.application.try_submit_material_result(command) {
                Ok(_) => {}
                Err((error, command)) if error.code == "runtime_busy" => {
                    self.pending_material_commands.push_front(command);
                    break;
                }
                Err((error, _)) => {
                    crate::jlog!(
                        "[Application] material result dropped code={} message={}",
                        error.code,
                        error.message
                    );
                }
            }
        }
    }
}

fn item_from_material(material: &crate::application::material_snapshot::MaterialView) -> Item {
    let status = match &material.status {
        crate::application::material_snapshot::PreparationStatus::Preparing => {
            Status::Preparing
        }
        crate::application::material_snapshot::PreparationStatus::Ready => Status::Ready,
        crate::application::material_snapshot::PreparationStatus::Error(error) => {
            Status::Error(error.clone())
        }
        crate::application::material_snapshot::PreparationStatus::Cancelled => {
            Status::Error("подготовка отменена".into())
        }
    };
    Item {
        id: material.id,
        name: material.name.clone(),
        kind: crate::application::materials::kind_label(material.kind).into(),
        src: material.src.clone(),
        pdf: material.pdf.clone(),
        pages: material.pages,
        status,
        slides: material.slides.clone(),
        repeat: material.repeat,
        linked: material.linked.clone(),
    }
}

/// Terminal-результаты preparation/hash: их нельзя вытеснять progress-
/// обновлениями, пока в bounded-очереди есть менее важные записи.
fn material_command_is_terminal(kind: u8) -> bool {
    matches!(kind, 1..=4)
}

/// Ключ coalescing для terminal observations материала. Разные виды
/// результата одного материала не заменяют друг друга; generation входит в
/// ключ, поэтому результат старого поколения не подменяет новый.
fn material_command_key(command: &AppCommand) -> Option<(u64, u8, u64)> {
    use crate::application::material_runtime::MaterialCommand;
    match command {
        AppCommand::Material(MaterialCommand::PreparationFinished { id, generation, .. }) => Some((*id, 1, *generation)),
        AppCommand::Material(MaterialCommand::IdentityReady { id, generation, .. }) => Some((*id, 2, *generation)),
        AppCommand::Material(MaterialCommand::IdentityObserved { id, generation, .. }) => Some((*id, 3, *generation)),
        AppCommand::Material(MaterialCommand::IdentityFailed { id, generation, .. }) => Some((*id, 4, *generation)),
        AppCommand::Material(MaterialCommand::UpdatePages { id, .. }) => Some((*id, 5, 0)),
        AppCommand::Material(MaterialCommand::UpdateRasterReadiness { id, .. }) => Some((*id, 6, 0)),
        AppCommand::Material(MaterialCommand::UpdateTransferState { id, .. }) => Some((*id, 7, 0)),
        AppCommand::Material(MaterialCommand::UpdateAgentReadiness { id, generation, .. }) => {
            Some((*id, 8, *generation))
        }
        _ => None,
    }
}
