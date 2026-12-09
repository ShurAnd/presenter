//! Переходный адаптер между egui `App` и прикладным runtime.
//!
//! Здесь сосредоточены только чтение snapshot, публикация наблюдения и приём
//! событий. Доменные решения ShowCoordinator/Fleet не переносятся сюда и не
//! дублируются. Адаптер будет удалён после подключения нового Controller GUI.

use std::sync::Arc;

use crate::application::commands::{
    AppCommand, CommandReply, RecoveryCommand, RecoveryObservation,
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
            "Application runtime: {} · rev {} · instance {} · режим {} · {} · операция: {} · fleet attached={} server={} pending={} backpressure={} forwarded={} overflow={}{} · циклов {}, команд {}, наблюдений {}, сроков {}, snapshot {}, gap {}",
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

    fn note_application_reply(&self, reply: CommandReply) {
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
        for event in self.application.drain_events(64) {
            match event {
                ApplicationEvent::RecoveryObservationDue => {
                    let observation = self.recovery_observation();
                    self.application.observe(observation);
                }
                ApplicationEvent::RecoveryFinishDue => {
                    if self.fleet_close_presentations() {
                        self.recovery_set_finish_pending(false);
                    }
                }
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

    /// Наблюдение о показе. Строится только по запросу runtime, а не каждый
    /// кадр; показываемое состояние не является подтверждением Agent.
    fn recovery_observation(&self) -> RecoveryObservation {
        let view = self.recovery_view();
        let active = self.show_service.active().is_some();
        let retired = self.show_service.retired().next().is_some();
        let saved = if view.enabled
            && view.prompt.is_none()
            && view.load_error.is_none()
            && (active || retired)
        {
            self.recovery_snapshot_for_observation(view.finish_pending)
                .map(Arc::new)
        } else {
            None
        };
        RecoveryObservation {
            saved,
            active,
            retired,
            controller_active: self.fleet.controller.handle.is_some(),
        }
    }
}
