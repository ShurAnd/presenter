//! Исполнение сетевой части NavigationPlan без App и egui.
//!
//! ShowCoordinator принимает прикладное решение и формирует план. Этот модуль
//! выполняет только transport-действия через FleetCommandSink и возвращает
//! структурированный результат. Отправка в очередь транспорта не означает
//! подтверждённого исполнения Agent — это отдельное состояние.

use std::collections::HashMap;

use presentator_fleet::protocol::{
    ChairmanAuthorityState, FileMeta, MediaControl, NativeAction, ShowReturnState, VideoControl,
};
use presentator_fleet::ControllerHandle;
use presentator_core::material::DisplayMode;
use crate::show_coordinator::{
    MediaGroupCommand, NativeActionCommand, OpenCommand, SlideCommand, VideoGroupCommand,
};

/// Минимальный интерфейс transport-действий. Production-реализация —
/// ControllerHandle; probe может использовать recording sink.
pub trait FleetCommandSink {
    fn media_control(
        &self,
        agent_id: &str,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        presentation_sha256: &str,
        slide: u32,
        shape_id: i32,
        control: MediaControl,
        media: Option<presentator_core::interactive::MediaIdentity>,
    ) -> Result<(), String>;

    fn native_action(
        &self,
        agent_id: &str,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        action: NativeAction,
    ) -> Result<(), String>;

    fn video_control(
        &self,
        agent_id: &str,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        control: VideoControl,
    ) -> Result<(), String>;

    fn go_to_slide(
        &self,
        agent_id: &str,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        position: u32,
    ) -> Result<(), String>;

    fn pse_go_to(
        &self,
        _agent_id: &str,
        _session_id: u64,
        _operation_id: u64,
        _show_id: u64,
        _position: u32,
        _semantic_step: Option<i32>,
    ) -> Result<(), String> {
        Err("PSE transport не поддерживается этим adapter".into())
    }

    fn go_to_click(
        &self,
        agent_id: &str,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        position: u32,
        click: i32,
        absolute_click: bool,
    ) -> Result<(), String>;

    fn open_presentation(
        &self,
        agent_id: &str,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        file: &FileMeta,
        display_mode: DisplayMode,
        slide: Option<u32>,
        total_slides: Option<u32>,
    ) -> Result<(), String>;

    fn close_presentation(
        &self,
        agent_id: &str,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
    ) -> Result<(), String>;

    fn chairman_authority(
        &self,
        agent_id: &str,
        session_id: u64,
        state: Option<&ChairmanAuthorityState>,
    ) -> Result<(), String>;

    fn show_return(
        &self,
        agent_id: &str,
        session_id: u64,
        state: Option<&ShowReturnState>,
    ) -> Result<(), String>;
}

impl FleetCommandSink for ControllerHandle {
    fn media_control(
        &self,
        agent_id: &str,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        presentation_sha256: &str,
        slide: u32,
        shape_id: i32,
        control: MediaControl,
        media: Option<presentator_core::interactive::MediaIdentity>,
    ) -> Result<(), String> {
        self.media_control(
            vec![(agent_id.to_string(), session_id)],
            operation_id,
            show_id,
            presentation_sha256.to_string(),
            slide,
            shape_id,
            control,
            media,
        )
    }

    fn native_action(
        &self,
        agent_id: &str,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        action: NativeAction,
    ) -> Result<(), String> {
        self.native_action(
            vec![(agent_id.to_string(), session_id)],
            operation_id,
            show_id,
            action,
        )
    }

    fn video_control(
        &self,
        agent_id: &str,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        control: VideoControl,
    ) -> Result<(), String> {
        self.video_control(
            vec![(agent_id.to_string(), session_id)],
            operation_id,
            show_id,
            control,
        )
    }

    fn go_to_slide(
        &self,
        agent_id: &str,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        position: u32,
    ) -> Result<(), String> {
        self.go_to_slide(
            vec![(agent_id.to_string(), session_id)],
            operation_id,
            show_id,
            position,
        )
    }

    fn pse_go_to(
        &self,
        agent_id: &str,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        position: u32,
        semantic_step: Option<i32>,
    ) -> Result<(), String> {
        self.pse_go_to(
            vec![(agent_id.to_string(), session_id)],
            operation_id,
            show_id,
            position,
            semantic_step,
        )
    }

    fn go_to_click(
        &self,
        agent_id: &str,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        position: u32,
        click: i32,
        absolute_click: bool,
    ) -> Result<(), String> {
        self.go_to_click(
            vec![(agent_id.to_string(), session_id)],
            operation_id,
            show_id,
            position,
            click,
            absolute_click,
        )
    }

    fn open_presentation(
        &self,
        agent_id: &str,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        file: &FileMeta,
        display_mode: DisplayMode,
        slide: Option<u32>,
        total_slides: Option<u32>,
    ) -> Result<(), String> {
        let targets = vec![(agent_id.to_string(), session_id)];
        if display_mode == DisplayMode::Raster {
            self.open_raster_presentation(
                targets,
                operation_id,
                show_id,
                file.clone(),
                slide.unwrap_or(1).max(1),
                total_slides.unwrap_or(1).max(1),
                presentator_fleet::raster::RASTER_PROFILE_1920X1080.into(),
                presentator_fleet::raster::RASTER_EXPORT_VERSION,
            )
        } else {
            self.open_presentation_with_mode(targets, operation_id, show_id, file.clone(), display_mode)
        }
    }

    fn close_presentation(
        &self,
        agent_id: &str,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
    ) -> Result<(), String> {
        self.close_presentation(
            vec![(agent_id.to_string(), session_id)],
            operation_id,
            show_id,
        )
    }

    fn chairman_authority(
        &self,
        agent_id: &str,
        session_id: u64,
        state: Option<&ChairmanAuthorityState>,
    ) -> Result<(), String> {
        self.send_chairman_authority(
            agent_id.to_string(),
            session_id,
            state.cloned(),
        )
    }

    fn show_return(
        &self,
        agent_id: &str,
        session_id: u64,
        state: Option<&ShowReturnState>,
    ) -> Result<(), String> {
        self.send_show_return(agent_id.to_string(), session_id, state.cloned())
    }
}

#[derive(Clone, Debug)]
pub struct DispatchParticipant {
    pub agent_id: String,
    pub display_mode: DisplayMode,
    pub animation_sync: bool,
}

#[derive(Clone, Debug, Default)]
pub struct DispatchView {
    pub ppt_closing: bool,
    pub powerpoint: bool,
    pub participants: Vec<DispatchParticipant>,
    pub sessions: HashMap<String, u64>,
}

impl DispatchView {
    fn participant(&self, agent_id: &str) -> Option<&DispatchParticipant> {
        self.participants.iter().find(|participant| participant.agent_id == agent_id)
    }
}

/// Узкий порт повторной проверки Raster. Реализуется GUI/platform адаптером;
/// сам исполнитель не знает о RasterPreparation.
pub trait RasterDispatchPort {
    fn recheck_active_raster(&mut self, agent_id: &str, slide: u32);
}

#[derive(Clone, Debug)]
pub struct DispatchFailure {
    pub kind: &'static str,
    pub agent_id: String,
    pub operation_id: u64,
    pub show_id: u64,
    pub error: String,
    pub video_failure: bool,
}

#[derive(Clone, Debug, Default)]
pub struct DispatchResult {
    pub sent: usize,
    pub stale_session: usize,
    pub no_connection: usize,
    pub invalid: usize,
    pub failures: Vec<DispatchFailure>,
}

impl DispatchResult {
    /// Число неуспешных получателей. `failures` содержит по записи на каждую
    /// stale/offline/invalid/transport-ошибку, поэтому категории нельзя
    /// складывать с длиной списка повторно. `max` покрывает ppt_closing-ветку,
    /// где blocked video учитывается без отдельной записи failure.
    pub fn failed(&self) -> usize {
        self.failures
            .len()
            .max(self.stale_session + self.no_connection + self.invalid)
    }
}

pub fn execute_actions(
    close: &[SlideCommand],
    open: &[OpenCommand],
    transition_open: &[OpenCommand],
    media: &[MediaGroupCommand],
    native_actions: &[NativeActionCommand],
    video: &[VideoGroupCommand],
    commands: &[SlideCommand],
    view: &DispatchView,
    sink: Option<&dyn FleetCommandSink>,
    raster: &mut dyn RasterDispatchPort,
) -> DispatchResult {
    let mut result = DispatchResult::default();
    if view.ppt_closing {
        result.no_connection = video.len();
        return result;
    }

    for command in close {
        if !valid_session(view, &command.agent_id, command.session_id) {
            result.stale_session += 1;
            result.failures.push(failure(
                "close",
                &command.agent_id,
                command.operation_id,
                command.show_id,
                "устаревшая сессия Agent",
                false,
            ));
            continue;
        }
        let Some(sink) = sink else {
            result.no_connection += 1;
            result.failures.push(failure(
                "close",
                &command.agent_id,
                command.operation_id,
                command.show_id,
                "Fleet-сервер не запущен",
                false,
            ));
            continue;
        };
        match sink.close_presentation(
            &command.agent_id,
            command.session_id,
            command.operation_id,
            command.show_id,
        ) {
            Ok(()) => result.sent += 1,
            Err(error) => result.failures.push(failure(
                "close",
                &command.agent_id,
                command.operation_id,
                command.show_id,
                error,
                false,
            )),
        }
    }

    for (kind, commands) in [("open", open), ("transition", transition_open)] {
        for command in commands {
            if !valid_session(view, &command.agent_id, command.session_id) {
                result.stale_session += 1;
                result.failures.push(failure(
                    kind,
                    &command.agent_id,
                    command.operation_id,
                    command.show_id,
                    "устаревшая сессия Agent",
                    false,
                ));
                continue;
            }
            let Some(sink) = sink else {
                result.no_connection += 1;
                result.failures.push(failure(
                    kind,
                    &command.agent_id,
                    command.operation_id,
                    command.show_id,
                    "Fleet-сервер не запущен",
                    false,
                ));
                continue;
            };
            match sink.open_presentation(
                &command.agent_id,
                command.session_id,
                command.operation_id,
                command.show_id,
                &command.file,
                command.display_mode,
                command.slide,
                command.total_slides,
            ) {
                Ok(()) => result.sent += 1,
                Err(error) => result.failures.push(failure(
                    kind,
                    &command.agent_id,
                    command.operation_id,
                    command.show_id,
                    error,
                    false,
                )),
            }
        }
    }

    for command in media {
        presentator_diagnostics::jlog!(
            "[ShowDispatch] MEDIA_DISPATCH agent={} session={} operation={} show={} slide={} shape={} control={:?}",
            command.agent_id,
            command.session_id,
            command.operation_id,
            command.show_id,
            command.slide_number,
            command.shape_id,
            command.control,
        );
        if !valid_session(view, &command.agent_id, command.session_id) {
            presentator_diagnostics::jlog!(
                "[ShowDispatch] MEDIA_TRANSPORT_RESULT agent={} operation={} result=rejected reason=stale_session",
                command.agent_id,
                command.operation_id,
            );
            result.stale_session += 1;
            result.failures.push(failure(
                "media",
                &command.agent_id,
                command.operation_id,
                command.show_id,
                "устаревшая сессия Agent",
                false,
            ));
            continue;
        }
        let Some(sink) = sink else {
            presentator_diagnostics::jlog!(
                "[ShowDispatch] MEDIA_TRANSPORT_RESULT agent={} operation={} result=rejected reason=no_connection",
                command.agent_id,
                command.operation_id,
            );
            result.no_connection += 1;
            result.failures.push(failure(
                "media",
                &command.agent_id,
                command.operation_id,
                command.show_id,
                "Fleet-сервер не запущен",
                false,
            ));
            continue;
        };
        match sink.media_control(
            &command.agent_id,
            command.session_id,
            command.operation_id,
            command.show_id,
            &command.presentation_sha256,
            command.slide_number,
            command.shape_id,
            command.control,
            command.media.clone(),
        ) {
            Ok(()) => {
                presentator_diagnostics::jlog!(
                    "[ShowDispatch] MEDIA_TRANSPORT_RESULT agent={} operation={} result=accepted",
                    command.agent_id,
                    command.operation_id,
                );
                result.sent += 1;
            }
            Err(error) => {
                presentator_diagnostics::jlog!(
                    "[ShowDispatch] MEDIA_TRANSPORT_RESULT agent={} operation={} result=rejected reason={error}",
                    command.agent_id,
                    command.operation_id,
                );
                result.failures.push(failure(
                    "media",
                    &command.agent_id,
                    command.operation_id,
                    command.show_id,
                    error,
                    false,
                ));
            }
        }
    }

    for command in native_actions {
        if !valid_session(view, &command.agent_id, command.session_id) {
            result.stale_session += 1;
            result.failures.push(failure(
                "native",
                &command.agent_id,
                command.operation_id,
                command.show_id,
                "устаревшая сессия Agent",
                false,
            ));
            continue;
        }
        let Some(sink) = sink else {
            result.no_connection += 1;
            result.failures.push(failure(
                "native",
                &command.agent_id,
                command.operation_id,
                command.show_id,
                "Fleet-сервер не запущен",
                false,
            ));
            continue;
        };
        match sink.native_action(
            &command.agent_id,
            command.session_id,
            command.operation_id,
            command.show_id,
            command.action.clone(),
        ) {
            Ok(()) => result.sent += 1,
            Err(error) => result.failures.push(failure(
                "native",
                &command.agent_id,
                command.operation_id,
                command.show_id,
                error,
                false,
            )),
        }
    }

    for command in video {
        if !valid_session(view, &command.agent_id, command.session_id) {
            result.stale_session += 1;
            result.failures.push(failure(
                "video",
                &command.agent_id,
                command.operation_id,
                command.show_id,
                "сессия Agent изменилась до отправки видео-команды",
                true,
            ));
            continue;
        }
        let Some(sink) = sink else {
            result.no_connection += 1;
            result.failures.push(failure(
                "video",
                &command.agent_id,
                command.operation_id,
                command.show_id,
                "Fleet-сервер не запущен",
                true,
            ));
            continue;
        };
        match sink.video_control(
            &command.agent_id,
            command.session_id,
            command.operation_id,
            command.show_id,
            command.control,
        ) {
            Ok(()) => result.sent += 1,
            Err(error) => result.failures.push(failure(
                "video",
                &command.agent_id,
                command.operation_id,
                command.show_id,
                error,
                true,
            )),
        }
    }

    for command in commands {
        if !valid_session(view, &command.agent_id, command.session_id) {
            result.stale_session += 1;
            result.failures.push(failure(
                "navigation",
                &command.agent_id,
                command.operation_id,
                command.show_id,
                "устаревшая сессия Agent",
                false,
            ));
            continue;
        }
        let Some(position) = command.position.index() else {
            result.invalid += 1;
            result.failures.push(failure(
                "navigation",
                &command.agent_id,
                command.operation_id,
                command.show_id,
                "позиция не является слайдом",
                false,
            ));
            continue;
        };
        if view.participant(&command.agent_id).is_some_and(|participant| {
            participant.display_mode == DisplayMode::Raster
        }) {
            raster.recheck_active_raster(&command.agent_id, position);
        }
        let Some(sink) = sink else {
            result.no_connection += 1;
            result.failures.push(failure(
                "navigation",
                &command.agent_id,
                command.operation_id,
                command.show_id,
                "Fleet-сервер не запущен",
                false,
            ));
            continue;
        };
        let animation_click = command.click_index.filter(|_| {
            view.powerpoint
                && view.participant(&command.agent_id).is_some_and(|participant| {
                    participant.animation_sync && participant.display_mode == DisplayMode::Native
                })
        });
        let sent = if view.participant(&command.agent_id).is_some_and(|participant| {
            participant.display_mode == DisplayMode::Pse
        }) {
            sink.pse_go_to(
                &command.agent_id,
                command.session_id,
                command.operation_id,
                command.show_id,
                position,
                command.click_index,
            )
        } else {
            match animation_click {
                Some(click) => sink.go_to_click(
                    &command.agent_id,
                    command.session_id,
                    command.operation_id,
                    command.show_id,
                    position,
                    click,
                    command.absolute_click,
                ),
                None => sink.go_to_slide(
                    &command.agent_id,
                    command.session_id,
                    command.operation_id,
                    command.show_id,
                    position,
                ),
            }
        };
        match sent {
            Ok(()) => result.sent += 1,
            Err(error) => result.failures.push(failure(
                "navigation",
                &command.agent_id,
                command.operation_id,
                command.show_id,
                error,
                false,
            )),
        }
    }

    result
}

fn valid_session(view: &DispatchView, agent_id: &str, session_id: u64) -> bool {
    view.sessions.get(agent_id) == Some(&session_id)
}

fn failure(
    kind: &'static str,
    agent_id: &str,
    operation_id: u64,
    show_id: u64,
    error: impl Into<String>,
    video_failure: bool,
) -> DispatchFailure {
    DispatchFailure {
        kind,
        agent_id: agent_id.to_string(),
        operation_id,
        show_id,
        error: error.into(),
        video_failure,
    }
}
