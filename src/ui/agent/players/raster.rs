use super::*;

pub struct RasterAgentAdapter<'a>(pub AgentAdapterContext<'a>);

impl RasterAgentAdapter<'_> {
    fn go_to(&mut self, request: &PlayerRequest, slide: u32) -> PlayerSubmission {
        let agent = match agent(&self.0) {
            Ok(agent) => agent,
            Err(error) => return error,
        };
        self.0.show.go_to_raster(
            request.identity.scope.session_id,
            request.identity.operation_id,
            request.identity.show_id,
            slide,
            agent,
        );
        PlayerSubmission::Dispatched
    }
}

impl PlayerAdapter for RasterAgentAdapter<'_> {
    fn capabilities(&self) -> PlayerCapabilities {
        EngineKind::Raster.capabilities()
    }

    fn try_submit(&mut self, request: PlayerRequest) -> PlayerSubmission {
        if let Some(error) = check_support(self, &request.command) {
            return error;
        }
        match &request.command {
            PlayerCommand::Open(_) => open(&mut self.0, request),
            PlayerCommand::Close => close(&mut self.0, &request),
            PlayerCommand::GoToSlide { slide, .. } => self.go_to(&request, *slide),
            PlayerCommand::Next | PlayerCommand::Previous => {
                let current = self.0.show.status.current_slide.unwrap_or(1);
                let next = if matches!(request.command, PlayerCommand::Next) {
                    current.saturating_add(1)
                } else {
                    current.saturating_sub(1).max(1)
                };
                self.go_to(&request, next)
            }
            PlayerCommand::Recover(position) => match position.slide {
                Some(slide) => self.go_to(&request, slide),
                None => PlayerSubmission::Unconfirmed(
                    "Raster recovery не содержит абсолютный слайд".into(),
                ),
            },
            _ => unsupported(EngineKind::Raster, &request.command),
        }
    }
}
