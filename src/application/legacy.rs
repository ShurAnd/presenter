//! Переходный адаптер между egui `App` и прикладным runtime.
//!
//! Здесь сосредоточены только чтение snapshot, публикация наблюдения и приём
//! событий. Доменные решения ShowCoordinator/Fleet не переносятся сюда и не
//! дублируются. Адаптер будет удалён после подключения нового Controller GUI.

use std::sync::Arc;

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

    pub(crate) fn submit_show(&self, command: ShowCommand) -> CommandReply {
        let reply = self.application.submit(AppCommand::Show(command));
        self.note_application_reply(reply.clone());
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
        self.apply_platform_effects();
        self.flush_effect_results();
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
    /// подтверждения команды. CommandId не повторяется.
    fn poll_pending_show_start(&mut self) {
        let Some((command, item_id, kind)) = self.pending_show_start else {
            return;
        };
        match self.application.command_result(command) {
            Some(CommandReply::ShowAccepted { sent, failed, .. }) => {
                self.pending_show_start = None;
                let source = self
                    .session
                    .items
                    .iter()
                    .find(|item| item.id == item_id)
                    .map(|item| item.src.to_string_lossy().into_owned());
                self.recovery_set_chairman_hint(None);
                self.recovery_set_source_error(None);
                self.recovery_set_material_hint(source, Some(item_id));
                self.confirm_start_local(sent > 0);
                self.ui.status = if failed > 0 {
                    format!(
                        "Группа подтверждена runtime; отправлено {sent}, ошибок {failed}; локальный запуск: {}",
                        kind.label()
                    )
                } else {
                    format!("Группа подтверждена runtime; локальный запуск: {}", kind.label())
                };
            }
            Some(CommandReply::Accepted { .. }) => {
                self.pending_show_start = None;
                let source = self
                    .session
                    .items
                    .iter()
                    .find(|item| item.id == item_id)
                    .map(|item| item.src.to_string_lossy().into_owned());
                self.recovery_set_chairman_hint(None);
                self.recovery_set_source_error(None);
                self.recovery_set_material_hint(source, Some(item_id));
                self.confirm_start_local(true);
                self.ui.status =
                    format!("Группа подтверждена runtime; локальный запуск: {}", kind.label());
            }
            Some(CommandReply::Rejected(error)) => {
                self.pending_show_start = None;
                self.ui.status = format!("Запуск отменён: {}", error.message);
            }
            Some(CommandReply::Cancelled { .. }) => {
                self.pending_show_start = None;
                self.ui.status = "Запуск отменён до исполнения (shutdown)".into();
            }
            Some(_) | None => {}
        }
    }

    /// Наблюдение о показе. Строится только по запросу runtime, а не каждый
    /// кадр; показываемое состояние не является подтверждением Agent.
    /// Исполнить типизированные платформенные эффекты runtime на UI-потоке.
    /// Отправка эффекта не считается исполнением: результат возвращается
    /// отдельной командой, а поздний/устаревший результат отбрасывается runtime.
    fn apply_platform_effects(&mut self) {
        use crate::application::effects::{EffectStatus, PlatformEffect};

        const MAX_EFFECT_RESULTS: usize = 64;
        let active = self.show.active();
        let current_group = active.map(|active| active.group_id).unwrap_or(0);
        let current_material = active
            .map(|active| active.material.sha256.clone())
            .unwrap_or_default();
        for effect in self.application.drain_platform_effects(32) {
            let id = effect.id();
            let generation = effect.generation();
            let (status, error) = match effect {
                // Close относится к конкретной группе и обязан освободить её
                // локальный ресурс даже после появления новой группы.
                PlatformEffect::CloseLocalGroup { group_id, .. } => {
                    self.operator_runtime_close_for_group(group_id);
                    (EffectStatus::Dispatched, None)
                }
                PlatformEffect::VideoControl {
                    group_id,
                    material_sha256,
                    control,
                    ..
                } => {
                    let identity_ok = group_id == current_group
                        && material_sha256.eq_ignore_ascii_case(&current_material);
                    if identity_ok {
                        self.operator_runtime_video_control(control);
                        (EffectStatus::Dispatched, None)
                    } else {
                        (
                            EffectStatus::Cancelled,
                            Some("video effect относится к другому показу".into()),
                        )
                    }
                }
                PlatformEffect::RasterRecheck {
                    group_id,
                    material_sha256,
                    agent_id,
                    slide,
                    ..
                } => {
                    if group_id == current_group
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
                PlatformEffect::SceneMaterialStarted { group_id, seeds, .. } => {
                    if group_id == current_group {
                        self.scene_material_started(&seeds);
                        (EffectStatus::Completed, None)
                    } else {
                        (
                            EffectStatus::Cancelled,
                            Some("scene effect относится к другой группе".into()),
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

}
