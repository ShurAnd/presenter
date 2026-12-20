use super::*;

impl AgentShow {
    pub(super) fn go_to_slide_inner(
        &mut self,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        slide_number: u32,
        agent: &AgentHandle,
    ) {
        let target = self
            .current
            .as_ref()
            .filter(|current| current.show_id == show_id && !current.closing)
            .map(|current| current.kind)
            .or_else(|| {
                self.queued_open
                    .as_ref()
                    .filter(|queued| queued.show_id == show_id)
                    .map(|queued| queued.kind)
            });
        let Some(kind) = target else {
            agent.reject_presentation(session_id, operation_id, show_id, "команда не относится к активному показу".into());
            return;
        };
        if !kind.supports_navigation() {
            agent.reject_presentation(session_id, operation_id, show_id, "формат не поддерживает навигацию по позициям".into());
            return;
        }
        if slide_number == 0 || self.status.total_slides.is_some_and(|total| slide_number > total) {
            agent.reject_presentation(session_id, operation_id, show_id, format!("номер {} вне допустимого диапазона", if kind == MaterialKind::Pdf { "страницы" } else { "слайда" }));
            return;
        }
        let request = GotoRequest { operation_id, show_id, slide: slide_number, click: None, absolute: false };
        if self.desired_goto == Some(request) || self.goto_in_flight.is_some_and(|flight| flight.request == request) {
            return;
        }
        // Обычный GoToSlide — абсолютный переход: незавершённые
        // последовательные шаги больше не являются обязательными.
        self.reset_sequence();
        self.desired_goto = Some(request);
        self.status.operation_id = operation_id;
        self.status.show_id = show_id;
        self.status.error = None;
        self.dirty = true;
        jlog!("[AgentShow] GOTO_ACCEPTED operation={operation_id} show={show_id} slide={slide_number}");
    }
}
