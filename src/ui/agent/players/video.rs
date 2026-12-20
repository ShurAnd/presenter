use super::*;
use crate::fleet::protocol::VideoControl;

pub struct VideoAgentAdapter<'a>(pub AgentAdapterContext<'a>);

impl PlayerAdapter for VideoAgentAdapter<'_> {
    fn capabilities(&self) -> PlayerCapabilities {
        EngineKind::Video.capabilities()
    }

    fn try_submit(&mut self, request: PlayerRequest) -> PlayerSubmission {
        if let Some(error) = check_support(self, &request.command) {
            return error;
        }
        let control = match &request.command {
            PlayerCommand::Open(_) => return open(&mut self.0, request),
            PlayerCommand::Close => return close(&mut self.0, &request),
            PlayerCommand::Play => VideoControl::Start,
            PlayerCommand::Pause => VideoControl::Pause,
            PlayerCommand::Resume => VideoControl::Resume,
            PlayerCommand::Stop => VideoControl::Stop,
            PlayerCommand::Restart => VideoControl::Restart,
            PlayerCommand::Mute(muted) => VideoControl::SetMuted(*muted),
            PlayerCommand::Seek { seconds, relative } => {
                let position = if *relative {
                    let Some(current) = self
                        .0
                        .show
                        .video
                        .as_ref()
                        .and_then(|video| video.status().position)
                    else {
                        return PlayerSubmission::Unconfirmed(
                            "относительный Seek не имеет подтверждённой позиции".into(),
                        );
                    };
                    current + seconds
                } else {
                    *seconds
                };
                VideoControl::Seek(position)
            }
            _ => return unsupported(EngineKind::Video, &request.command),
        };
        let agent = match agent(&self.0) {
            Ok(agent) => agent,
            Err(error) => return error,
        };
        self.0.show.video_control_inner(
            request.identity.scope.session_id,
            request.identity.operation_id,
            request.identity.show_id,
            control,
            agent,
        );
        PlayerSubmission::Dispatched
    }
}
