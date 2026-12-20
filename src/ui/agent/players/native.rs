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
                self.0.show.go_to_click(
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
                    self.0.show.go_to_click(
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
