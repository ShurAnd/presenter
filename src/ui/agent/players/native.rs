use super::*;
use crate::fleet::protocol::NativeAction;

pub struct NativeAgentAdapter<'a>(pub AgentAdapterContext<'a>);

impl NativeAgentAdapter<'_> {
    fn action(&mut self, request: &PlayerRequest, action: NativeAction) -> PlayerSubmission {
        let agent = match agent(&self.0) {
            Ok(agent) => agent,
            Err(error) => return error,
        };
        self.0.show.native_action_inner(
            request.identity.scope.session_id,
            request.identity.operation_id,
            request.identity.show_id,
            action,
            agent,
        );
        PlayerSubmission::Dispatched
    }
}

impl PlayerAdapter for NativeAgentAdapter<'_> {
    fn capabilities(&self) -> PlayerCapabilities {
        let mut capabilities = EngineKind::NativePowerPoint.capabilities();
        capabilities.triggers = self.0.show.animation_analysis.is_some();
        capabilities
    }

    fn supports(&self, command: &PlayerCommand) -> CapabilitySupport {
        if matches!(command, PlayerCommand::Trigger(_)) && self.0.show.animation_analysis.is_none() {
            return CapabilitySupport::Unknown;
        }
        match command {
            PlayerCommand::Hyperlink(_) | PlayerCommand::LastViewed { .. } => {
                CapabilitySupport::Unsupported
            }
            _ => self.capabilities().supports(command),
        }
    }

    fn try_submit(&mut self, request: PlayerRequest) -> PlayerSubmission {
        if let Some(error) = check_support(self, &request.command) {
            return error;
        }
        match &request.command {
            PlayerCommand::Open(_) => open(&mut self.0, request),
            PlayerCommand::Close => close(&mut self.0, &request),
            PlayerCommand::Next => self.action(&request, NativeAction::Next),
            PlayerCommand::Previous => self.action(&request, NativeAction::Previous),
            PlayerCommand::Trigger(trigger) => self.action(
                &request,
                NativeAction::ActivateTrigger {
                    trigger: trigger.clone(),
                },
            ),
            PlayerCommand::GoToSlide { slide, .. } => {
                let agent = match agent(&self.0) {
                    Ok(agent) => agent,
                    Err(error) => return error,
                };
                self.0.show.go_to_slide_inner(
                    request.identity.scope.session_id,
                    request.identity.operation_id,
                    request.identity.show_id,
                    *slide,
                    agent,
                );
                PlayerSubmission::Dispatched
            }
            PlayerCommand::GoToClick {
                slide,
                click,
                absolute,
            } => {
                let agent = match agent(&self.0) {
                    Ok(agent) => agent,
                    Err(error) => return error,
                };
                self.0.show.go_to_click_inner(
                    request.identity.scope.session_id,
                    request.identity.operation_id,
                    request.identity.show_id,
                    *slide,
                    *click,
                    *absolute,
                    agent,
                );
                PlayerSubmission::Dispatched
            }
            PlayerCommand::Recover(position) => match position.slide {
                Some(slide) => {
                    let agent = match agent(&self.0) {
                        Ok(agent) => agent,
                        Err(error) => return error,
                    };
                    self.0.show.go_to_click_inner(
                        request.identity.scope.session_id,
                        request.identity.operation_id,
                        request.identity.show_id,
                        slide,
                        position.click.unwrap_or(0),
                        true,
                        agent,
                    );
                    PlayerSubmission::Dispatched
                }
                None => PlayerSubmission::Unconfirmed(
                    "Native recovery не содержит абсолютный слайд".into(),
                ),
            },
            PlayerCommand::EmbeddedMedia { slide, shape_id, media, control } => {
                let agent = match agent(&self.0) {
                    Ok(agent) => agent,
                    Err(error) => return error,
                };
                self.0.show.native_media_control(
                    request.identity.scope.session_id,
                    request.identity.operation_id,
                    request.identity.show_id,
                    &request.identity.material_sha256,
                    *slide,
                    *shape_id,
                    media_control(*control),
                    media.clone(),
                    agent,
                );
                PlayerSubmission::Dispatched
            }
            _ => unsupported(EngineKind::NativePowerPoint, &request.command),
        }
    }
}

fn media_control(control: EmbeddedMediaControl) -> MediaControl {
    match control {
        EmbeddedMediaControl::Play => MediaControl::Play,
        EmbeddedMediaControl::Pause => MediaControl::Pause,
        EmbeddedMediaControl::Resume => MediaControl::Resume,
        EmbeddedMediaControl::Stop => MediaControl::Stop,
        EmbeddedMediaControl::Restart => MediaControl::Restart,
        EmbeddedMediaControl::Mute => MediaControl::Mute,
        EmbeddedMediaControl::Unmute => MediaControl::Unmute,
    }
}


impl AgentShow {
    pub(super) fn go_to_click_inner(
        &mut self,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        slide_number: u32,
        click_index: i32,
        absolute: bool,
        agent: &AgentHandle,
    ) {
        let Some(current) = self
            .current
            .as_ref()
            .filter(|current| current.show_id == show_id && !current.closing)
        else {
            agent.reject_presentation(
                session_id,
                operation_id,
                show_id,
                "команда не относится к активному показу".into()
            );
            return;
        };
        if current.kind != MaterialKind::PowerPoint
            || current.display_mode != DisplayMode::Native
        {
            agent.reject_presentation(
                session_id,
                operation_id,
                show_id,
                "шаги анимации поддерживает только Native PowerPoint".into()
            );
            return;
        }
        if slide_number == 0
            || self
                .status
                .total_slides
                .is_some_and(|total| slide_number > total)
        {
            agent.reject_presentation(
                session_id,
                operation_id,
                show_id,
                format!("номер слайда {slide_number} вне допустимого диапазона")
            );
            return;
        }
        if !click_target_allowed(
            self.status.current_slide,
            self.status.click_count,
            slide_number,
            click_index
        ) {
            agent.reject_presentation(
                session_id,
                operation_id,
                show_id,
                "недопустимый шаг анимации".into()
            );
            return;
        }
        let request = GotoRequest {
            operation_id,
            show_id,
            slide: slide_number,
            click: Some(click_index),
            absolute
        };
        match self.accept_goto_request(request) {
            GotoAccept::Accepted => {}
            GotoAccept::Duplicate | GotoAccept::Overflow => return,
        }
        self.status.operation_id = operation_id;
        self.status.show_id = show_id;
        self.status.error = None;
        self.dirty = true;
        jlog!(
            "[AgentShow] GOTO_CLICK_ACCEPTED operation={operation_id} show={show_id} slide={slide_number} click={click_index} queue={}",
            self.goto_sequence.len()
        );
    }
}


impl AgentShow {
    pub(super) fn native_action_inner(
        &mut self,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        action: crate::fleet::protocol::NativeAction,
        agent: &AgentHandle,
    ) {
        let Some(current) = self
            .current
            .as_ref()
            .filter(|current| current.show_id == show_id && !current.closing)
        else {
            agent.reject_presentation(
                session_id,
                operation_id,
                show_id,
                "команда не относится к активному показу".into()
            );
            return;
        };
        if current.kind != MaterialKind::PowerPoint
            || current.display_mode != DisplayMode::Native
        {
            agent.reject_presentation(
                session_id,
                operation_id,
                show_id,
                "прямое действие доступно только Native PowerPoint".into()
            );
            return;
        }
        if operation_id == 0 || operation_id <= current.native_action_last_operation {
            jlog!(
                "[AgentShow] NATIVE_NAV_DUPLICATE_IGNORED operation={operation_id} last={} show={show_id}",
                current.native_action_last_operation
            );
            return;
        }
        if self.native_action_inflight.len() >= MAX_NATIVE_ACTION_SEQUENCE {
            agent.reject_presentation(
                session_id,
                operation_id,
                show_id,
                "очередь прямых Native-действий заполнена".into(),
            );
            jlog!(
                "[AgentShow] NATIVE_NAV_SEQUENCE_OVERFLOW operation={operation_id} show={show_id} limit={MAX_NATIVE_ACTION_SEQUENCE}"
            );
            return;
        }
        let gen = current.com_gen;
        if let crate::fleet::protocol::NativeAction::ActivateTrigger { trigger } = &action {
            if self.status.current_slide != Some(trigger.slide_number)
                || !current.file.sha256.eq_ignore_ascii_case(&trigger.presentation_sha256)
            {
                agent.reject_presentation(
                    session_id,
                    operation_id,
                    show_id,
                    "trigger slide/material не совпадает с активным Native показом".into(),
                );
                return;
            }
        }
        let current_sha256 = current.file.sha256.clone();
        let request_id = self.next_goto_request_id();
        let action_for_log = action.clone();
        let trigger_for_flight = match &action {
            crate::fleet::protocol::NativeAction::ActivateTrigger { trigger } => Some(trigger.clone()),
            _ => None,
        };
        let dispatch = match action {
            crate::fleet::protocol::NativeAction::Next => {
                self.host.native_action(gen, request_id, ppt::NavAction::Next)
            }
            crate::fleet::protocol::NativeAction::Previous => {
                self.host.native_action(gen, request_id, ppt::NavAction::Previous)
            }
            crate::fleet::protocol::NativeAction::ActivateTrigger { trigger } => {
                let sha = current_sha256.to_ascii_lowercase();
                match self.animation_analysis.as_ref().filter(|_| {
                    self.animation_analysis_sha.as_deref() == Some(sha.as_str())
                }) {
                    Some(analysis) => resolve_native_trigger(analysis, &sha, &trigger)
                        .and_then(|definition| self.host.native_trigger(gen, request_id, definition)),
                    None => Err("локальный PPTX analysis Agent ещё не готов для Native trigger".into()),
                }
            }
        };
        self.status.trigger = None;
        match dispatch {
            Ok(()) => {
                if let Some(current) = self.current.as_mut() {
                    current.native_action_last_operation = operation_id;
                }
                self.native_action_inflight
                    .push_back(AgentNativeActionFlight {
                        request_id,
                        operation_id,
                        show_id,
                        deadline: Instant::now() + NATIVE_ACTION_CONFIRM_TIMEOUT,
                        trigger: trigger_for_flight,
                    });
                // operation_id публикуется только terminal completion, иначе
                // промежуточная позиция предыдущего действия выглядела бы как
                // подтверждение нового.
                self.status.error = None;
                self.dirty = true;
                jlog!(
                    "[AgentShow] NATIVE_NAV_ACTION_DISPATCHED operation={operation_id} show={show_id} gen={gen} request={request_id} action={action_for_log:?}"
                );
            }
            Err(error) => {
                agent.reject_presentation(session_id, operation_id, show_id, error);
            }
        }
    }
}
