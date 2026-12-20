use super::*;
use crate::fleet::protocol::NativeAction;

pub struct PseAgentAdapter<'a>(pub AgentAdapterContext<'a>);

impl PlayerAdapter for PseAgentAdapter<'_> {
    fn capabilities(&self) -> PlayerCapabilities {
        EngineKind::OoxmlPowerPoint.capabilities()
    }

    fn supports(&self, command: &PlayerCommand) -> CapabilitySupport {
        match command {
            PlayerCommand::LastViewed { .. } | PlayerCommand::Hyperlink(_) => {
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
            PlayerCommand::Next | PlayerCommand::Previous => {
                let action = if matches!(request.command, PlayerCommand::Next) {
                    NativeAction::Next
                } else {
                    NativeAction::Previous
                };
                let agent = match agent(&self.0) {
                    Ok(agent) => agent,
                    Err(error) => return error,
                };
                self.0.show.pse_native_action(
                    request.identity.scope.session_id,
                    request.identity.operation_id,
                    request.identity.show_id,
                    action,
                    agent,
                );
                PlayerSubmission::Dispatched
            }
            PlayerCommand::Trigger(trigger) => {
                let agent = match agent(&self.0) {
                    Ok(agent) => agent,
                    Err(error) => return error,
                };
                self.0.show.pse_native_action(
                    request.identity.scope.session_id,
                    request.identity.operation_id,
                    request.identity.show_id,
                    NativeAction::ActivateTrigger {
                        trigger: trigger.clone(),
                    },
                    agent,
                );
                PlayerSubmission::Dispatched
            }
            PlayerCommand::GoToSlide {
                slide,
                semantic_step,
            } => {
                let agent = match agent(&self.0) {
                    Ok(agent) => agent,
                    Err(error) => return error,
                };
                if semantic_step.is_some() {
                    self.0.show.pse_go_to_inner(
                        request.identity.scope.session_id,
                        request.identity.operation_id,
                        request.identity.show_id,
                        *slide,
                        *semantic_step,
                        agent,
                    );
                } else {
                    self.0.show.go_to_slide_inner(
                        request.identity.scope.session_id,
                        request.identity.operation_id,
                        request.identity.show_id,
                        *slide,
                        agent,
                    );
                }
                PlayerSubmission::Dispatched
            }
            PlayerCommand::Recover(position) => match position.slide {
                Some(slide) => {
                    let agent = match agent(&self.0) {
                        Ok(agent) => agent,
                        Err(error) => return error,
                    };
                    self.0.show.pse_go_to_inner(
                        request.identity.scope.session_id,
                        request.identity.operation_id,
                        request.identity.show_id,
                        slide,
                        position.click,
                        agent,
                    );
                    PlayerSubmission::Dispatched
                }
                None => PlayerSubmission::Unconfirmed(
                    "PSE recovery не содержит абсолютный semantic slide".into(),
                ),
            },
            PlayerCommand::EmbeddedMedia { slide, shape_id, media, control } => {
                let agent = match agent(&self.0) {
                    Ok(agent) => agent,
                    Err(error) => return error,
                };
                self.0.show.pse_media_control(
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
            _ => unsupported(EngineKind::OoxmlPowerPoint, &request.command),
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
