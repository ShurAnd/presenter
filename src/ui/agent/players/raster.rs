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


impl AgentShow {
    pub(super) fn go_to_raster(
        &mut self,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        slide_number: u32,
        agent: &AgentHandle,
    ) {
        self.reset_sequence();
        if slide_number == 0 {
            agent.reject_presentation(session_id, operation_id, show_id, "номер слайда не задан".into());
            return;
        }
        let total = raster_navigation_total(
            self.current.as_ref(),
            self.raster.as_ref().and_then(agent_raster::RasterRuntime::total),
            self.status.total_slides,
            show_id,
        );
        if total.is_some_and(|total| slide_number > total) {
            agent.reject_presentation(
                session_id,
                operation_id,
                show_id,
                format!("номер {slide_number} вне допустимого диапазона"),
            );
            return;
        }
        if self.current.as_ref().is_none_or(|current| current.show_id != show_id || current.closing) {
            // Open ещё в очереди: цель будет применена после создания runtime.
            self.desired_goto = Some(GotoRequest { operation_id, show_id, slide: slide_number, click: None, absolute: false });
            self.status.operation_id = operation_id;
            self.status.show_id = show_id;
            self.status.error = Some(format!("Raster: ожидается открытие показа для слайда {slide_number}"));
            self.dirty = true;
            return;
        }
        let Some(raster) = self.raster.as_mut() else {
            agent.reject_presentation(session_id, operation_id, show_id, "Raster runtime не запущен".into());
            return;
        };
        // Ручная синхронизация с уже показанным слайдом подтверждает факт
        // отображения и не должна ждать нового PNG.
        if raster.shown() == Some(slide_number) {
            // Отменяем возможный более новый целевой слайд: оператор явно
            // синхронизирует показ на уже отображённом кадре.
            let _ = raster.request(slide_number);
            self.raster_wait_slide = None;
            self.status.operation_id = operation_id;
            self.status.show_id = show_id;
            self.status.current_slide = Some(slide_number);
            self.status.total_slides = raster.total().or(total);
            self.status.display_mode = DisplayMode::Raster;
            self.status.error = None;
            self.dirty = true;
            jlog!(
                "[AgentShow] RASTER_CONFIRMED operation={operation_id} show={show_id} slide={slide_number}"
            );
            return;
        }
        if let Err(error) = raster.request(slide_number) {
            agent.reject_presentation(session_id, operation_id, show_id, error);
            return;
        }
        let now = Instant::now();
        self.raster_wait_slide = Some(slide_number);
        self.raster_retry_at = now + RASTER_RETRY_INTERVAL;
        self.raster_wait_deadline = now + RASTER_GOTO_TIMEOUT;
        self.status.operation_id = operation_id;
        self.status.show_id = show_id;
        self.status.display_mode = DisplayMode::Raster;
        self.status.error = Some(format!("Raster: ожидается изображение слайда {slide_number}"));
        self.dirty = true;
        jlog!("[AgentShow] RASTER_GOTO operation={operation_id} show={show_id} slide={slide_number}");
    }
}
