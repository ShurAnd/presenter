use super::*;

pub struct ImageAgentAdapter<'a>(pub AgentAdapterContext<'a>);

impl PlayerAdapter for ImageAgentAdapter<'_> {
    fn capabilities(&self) -> PlayerCapabilities {
        EngineKind::Image.capabilities()
    }

    fn try_submit(&mut self, request: PlayerRequest) -> PlayerSubmission {
        if let Some(error) = check_support(self, &request.command) {
            return error;
        }
        match &request.command {
            PlayerCommand::Open(_) => open(&mut self.0, request),
            PlayerCommand::Close => close(&mut self.0, &request),
            _ => unsupported(EngineKind::Image, &request.command),
        }
    }
}
