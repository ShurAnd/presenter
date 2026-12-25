use std::time::{Duration, Instant};

use presentator_core::material::{DisplayMode, ShowPosition};
use presentator_diagnostics::jlog;
use presentator_fleet::protocol::{PresentationFocus, PresentationPhase, PresentationStatus};

use super::{
    apply_status, recovery, same_material, send_pending, update_total, ActiveShow, AgentSession,
    NavigationPlan, OpenCommand, PendingSlide, SlideCommand, LOCAL_TARGET,
    SLIDE_CONFIRM_TIMEOUT,
};

const DISPLAY_PREPARE_TIMEOUT: Duration = Duration::from_secs(60);
pub(super) const DISPLAY_SWITCH_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayTransitionPhase {
    /// Ожидание готовности нового runtime с оригинальным PPTX.
    Preparing,
    /// Отправлено Close прежнего runtime, ожидается подтверждённый Idle.
    ClosingOld,
    /// Отправлен Open нового runtime с отдельным show_id, ожидается Shown.
    OpeningNew,
    /// Новый runtime показан; восстанавливается последняя цель группы.
    Navigating,
    /// Переключение остановлено; желаемый режим сохранён для повтора/выбора.
    Failed,
}

/// Единственный lifecycle управляемой смены Native/PSE для одного Agent.
/// Recovery либо завершается до создания этого состояния, либо поглощает его
/// при reconnect; параллельные Open двух владельцев не создаются.
#[derive(Clone, Debug)]
pub struct DisplayTransition {
    pub desired: DisplayMode,
    pub phase: DisplayTransitionPhase,
    /// Прежний runtime-показ участника. Нужен для сопоставления Idle.
    pub old_show_id: u64,
    /// Новый runtime-показ участника; 0 до подтверждённого закрытия старого.
    pub new_show_id: u64,
    /// Режим, который был запрошен для нового runtime. Позволяет отличить
    /// изменение желания оператора от фактической подмены режима Agent.
    pub open_mode: Option<DisplayMode>,
    pub close_operation: u64,
    pub open_operation: u64,
    pub error: Option<String>,
    pub deadline: Instant,
}

impl DisplayTransition {
    pub(crate) fn preparing(desired: DisplayMode, old_show_id: u64, now: Instant) -> Self {
        Self {
            desired,
            phase: DisplayTransitionPhase::Preparing,
            old_show_id,
            new_show_id: 0,
            open_mode: None,
            close_operation: 0,
            open_operation: 0,
            error: None,
            deadline: now + DISPLAY_PREPARE_TIMEOUT,
        }
    }

    fn prepare_again(&mut self, old_show_id: u64, now: Instant) {
        *self = Self::preparing(self.desired, old_show_id, now);
    }

    fn fail(&mut self, error: String, now: Instant) {
        self.phase = DisplayTransitionPhase::Failed;
        self.error = Some(error);
        self.deadline = now;
    }

    fn begin_closing(&mut self, operation_id: u64, now: Instant) {
        self.phase = DisplayTransitionPhase::ClosingOld;
        self.close_operation = operation_id;
        self.deadline = now + DISPLAY_SWITCH_TIMEOUT;
        self.error = None;
    }

    fn begin_opening(&mut self, new_show_id: u64, operation_id: u64, now: Instant) {
        self.phase = DisplayTransitionPhase::OpeningNew;
        self.new_show_id = new_show_id;
        self.open_mode = Some(self.desired);
        self.open_operation = operation_id;
        self.error = None;
        self.deadline = now + DISPLAY_SWITCH_TIMEOUT;
    }

    fn begin_navigating(&mut self) {
        self.phase = DisplayTransitionPhase::Navigating;
        self.error = None;
    }
}

/// Изменить желаемый режим без перезаписи next preference. Пока существует
/// RecoveryState, новый режим применяет его следующий Open, а не второй автомат.
pub(super) fn request(
    participant: &mut AgentSession,
    mode: DisplayMode,
    intent_seq: u64,
    now: Instant,
) -> Result<(), String> {
    if participant.locally_closed {
        return Err("Локально закрытый показ нужно сначала вернуть; переключение режима недоступно".into());
    }
    participant.display_mode = mode;
    participant.error = None;
    if recovery::display_mode_changed(participant, intent_seq) {
        return Ok(());
    }
    let actual = participant.actual_display_mode;
    if let Some(transition) = participant.display_transition.as_mut() {
        if transition.phase != DisplayTransitionPhase::Failed {
            if transition.phase == DisplayTransitionPhase::Preparing && actual == Some(mode) {
                // Close ещё не отправлялся, поэтому подготовку можно отменить.
                participant.display_transition = None;
                participant.pending = None;
                participant.inflight = None;
                return Ok(());
            }
            if transition.phase == DisplayTransitionPhase::Navigating && actual != Some(mode) {
                // Текущий runtime уже показан, но оператор выбрал другой режим.
                transition.prepare_again(participant.show_id, now);
            }
            // Сохраняем уже отправленные Close/Open и их operation_id. После
            // подтверждения нового runtime будет выполнена актуальная цель.
            transition.desired = mode;
            transition.error = None;
            if transition.phase == DisplayTransitionPhase::Preparing {
                transition.deadline = now + DISPLAY_PREPARE_TIMEOUT;
            }
            return Ok(());
        }
    }
    if actual == Some(mode) {
        participant.display_transition = None;
        participant.pending = None;
        participant.inflight = None;
        return Ok(());
    }
    participant.pending = None;
    participant.inflight = None;
    if !participant.online {
        // Recovery при подключении применит назначенный режим.
        participant.display_transition = None;
        return Ok(());
    }
    participant.display_transition = Some(DisplayTransition::preparing(
        mode,
        participant.show_id,
        now,
    ));
    Ok(())
}

/// После подтверждённой готовности нового runtime отправить Close старого.
pub(super) fn begin_close(
    active: &mut ActiveShow,
    agent_id: &str,
    now: Instant,
    next_operation: &mut dyn FnMut() -> u64,
) -> Result<Option<SlideCommand>, String> {
    if active.closing {
        return Err("группа показа закрывается".into());
    }
    let participant = active
        .participants
        .get_mut(agent_id)
        .ok_or("Agent не участвует в активном мероприятии")?;
    let Some(transition) = participant.display_transition.as_ref() else {
        return Ok(None);
    };
    if transition.phase != DisplayTransitionPhase::Preparing {
        return Ok(None);
    }
    if participant.actual_display_mode == Some(transition.desired) {
        participant.display_mode = transition.desired;
        participant.display_transition = None;
        participant.pending = None;
        participant.inflight = None;
        return Ok(None);
    }
    if !participant.online {
        return Err("Agent не подключён".into());
    }
    if participant.phase != PresentationPhase::Shown {
        return Ok(None);
    }
    if participant.show_id == 0 {
        return Err("прежний показ не имеет идентификатора".into());
    }
    let operation_id = next_operation();
    let show_id = participant.show_id;
    let session_id = participant.session_id;
    let desired = transition.desired;
    let transition = participant.display_transition.as_mut().expect("transition checked");
    transition.old_show_id = show_id;
    transition.begin_closing(operation_id, now);
    participant.pending = None;
    participant.inflight = None;
    jlog!(
        "[ShowCoordinator] DISPLAY_CLOSE agent={agent_id} show={show_id} desired={desired:?} operation={operation_id}"
    );
    Ok(Some(SlideCommand {
        agent_id: agent_id.into(),
        session_id,
        show_id,
        operation_id,
        position: ShowPosition::NotApplicable,
        click_index: None,
        absolute_click: false,
    }))
}

/// Если прежний runtime уже закрыт, создать новый runtime с актуальной целью.
pub(super) fn begin_open(
    active: &mut ActiveShow,
    agent_id: &str,
    now: Instant,
    next_operation: &mut dyn FnMut() -> u64,
) -> Result<Option<OpenCommand>, String> {
    if active.closing {
        return Err("группа показа закрывается".into());
    }
    let target = active.target_slide.index();
    let total = active.total_slides;
    let material = active.material.clone();
    let intent_seq = active.intent_seq;
    let participant = active
        .participants
        .get_mut(agent_id)
        .ok_or("Agent не участвует в активном мероприятии")?;
    let Some(transition) = participant.display_transition.as_ref() else {
        return Ok(None);
    };
    if transition.phase != DisplayTransitionPhase::Preparing
        || participant.phase != PresentationPhase::Idle
        || participant.actual_display_mode.is_some()
        || participant.locally_closed
    {
        return Ok(None);
    }
    let new_show_id = next_operation();
    let open_operation = next_operation();
    participant.show_id = new_show_id;
    participant.semantic_clicks.clear();
    participant.phase = PresentationPhase::Preparing;
    participant.current_position = None;
    participant.actual_display_mode = None;
    participant.pending = None;
    participant.inflight = None;
    participant.error = None;
    let desired = transition.desired;
    let transition = participant.display_transition.as_mut().expect("transition checked");
    transition.begin_opening(new_show_id, open_operation, now);
    jlog!(
        "[ShowCoordinator] DISPLAY_OPEN agent={agent_id} new={new_show_id} desired={desired:?} operation={open_operation}"
    );
    Ok(Some(OpenCommand {
        agent_id: agent_id.into(),
        session_id: participant.session_id,
        show_id: new_show_id,
        operation_id: open_operation,
        intent_seq,
        file: material,
        display_mode: desired,
        slide: target.filter(|_| desired == DisplayMode::Pse),
        total_slides: total,
    }))
}

pub(super) fn fail(participant: &mut AgentSession, error: String) {
    if let Some(transition) = participant.display_transition.as_mut() {
        transition.fail(error.clone(), Instant::now());
    }
    participant.error = Some(error);
}

pub(super) fn expire(active: &mut ActiveShow, now: Instant) {
    for participant in active.participants.values_mut() {
        let Some(transition) = participant.display_transition.as_mut() else {
            continue;
        };
        if matches!(
            transition.phase,
            DisplayTransitionPhase::Preparing
                | DisplayTransitionPhase::ClosingOld
                | DisplayTransitionPhase::OpeningNew
        ) && now >= transition.deadline
        {
            let message = match transition.phase {
                DisplayTransitionPhase::Preparing => {
                    "Не удалось подготовить новый режим показа; прежний показ сохранён, повторите выбор"
                }
                DisplayTransitionPhase::ClosingOld => {
                    "Не подтверждено закрытие прежнего runtime; новый режим не открыт"
                }
                _ => "Не подтверждено открытие нового runtime; выберите режим или повторите",
            };
            transition.fail(message.into(), now);
            participant.pending = None;
            participant.inflight = None;
            participant.error = transition.error.clone();
        }
    }
}

/// Восстановить последнюю цель группы для уже показанного нового runtime.
pub(super) fn sync_targets(
    active: &mut ActiveShow,
    now: Instant,
    next_operation: &mut dyn FnMut() -> u64,
) -> NavigationPlan {
    let mut plan = NavigationPlan::default();
    if active.closing {
        return plan;
    }
    let Some(target) = active.target_slide.index() else {
        return plan;
    };
    for participant in active.participants.values_mut() {
        if participant.agent_id == LOCAL_TARGET {
            continue;
        }
        let Some(transition) = participant.display_transition.as_ref() else {
            continue;
        };
        if transition.phase != DisplayTransitionPhase::Navigating {
            continue;
        }
        if participant.phase != PresentationPhase::Shown
            || participant.actual_display_mode != Some(transition.desired)
        {
            continue;
        }
        let synchronized = participant.current_position == Some(ShowPosition::Indexed(target))
            && participant.pending.is_none()
            && participant.inflight.is_none();
        if synchronized {
            participant.display_transition = None;
            participant.locally_closed = false;
            participant.error = None;
            continue;
        }
        if participant.current_position == Some(ShowPosition::Indexed(target)) {
            // Запоздалая операция уже не может изменить фактическую цель.
            participant.pending = None;
            participant.inflight = None;
            participant.display_transition = None;
            participant.error = None;
            continue;
        }
        if participant.pending.as_ref().is_some_and(|pending| pending.target_slide == target)
            && participant.inflight.is_none()
        {
            continue;
        }
        participant.pending = None;
        participant.inflight = None;
        let operation_id = next_operation();
        participant.pending = Some(PendingSlide {
            operation_id,
            target_slide: target,
            target_click: None,
            absolute_click: false,
            sent: false,
            accepted: false,
            deadline: now + SLIDE_CONFIRM_TIMEOUT,
            error: None,
            force: false,
        });
        send_pending(participant, &mut plan);
    }
    plan
}

/// Применить только observation прежнего или нового ShowId этого перехода.
pub(super) fn on_status(
    active: &mut ActiveShow,
    agent_id: &str,
    status: &PresentationStatus,
    now: Instant,
    next_operation: &mut dyn FnMut() -> u64,
) -> Option<NavigationPlan> {
    let (kind, transition, session_ok, navigation_operation) = {
        let participant = active.participants.get(agent_id)?;
        let transition = participant.display_transition.clone()?;
        let navigation_operation = participant
            .pending
            .as_ref()
            .map(|pending| pending.operation_id)
            .or_else(|| participant.inflight.map(|(operation_id, _)| operation_id));
        let relevant = status.show_id == transition.old_show_id
            || (transition.new_show_id != 0 && status.show_id == transition.new_show_id);
        if !relevant {
            return None;
        }
        let material_ok = same_material(&active.material, status.file.as_ref())
            || (status.phase == PresentationPhase::Idle && status.file.is_none());
        if !material_ok {
            return None;
        }
        let session_ok = participant.session_id == status.session_id;
        (active.kind, transition, session_ok, navigation_operation)
    };
    if !session_ok {
        // Новую сессию ведёт recovery с сохранённым display_mode.
        return Some(NavigationPlan::default());
    }
    if transition.new_show_id != 0
        && status.show_id == transition.old_show_id
        && matches!(
            transition.phase,
            DisplayTransitionPhase::OpeningNew | DisplayTransitionPhase::Navigating
        )
    {
        // Запоздалый статус прежнего runtime не относится к новому показу.
        return Some(NavigationPlan::default());
    }
    let controlled_close = status.confirmed
        && !(status.error.is_some() && status.focus != PresentationFocus::Unconfirmed)
        && matches!(transition.phase, DisplayTransitionPhase::ClosingOld)
        && status.phase == PresentationPhase::Idle
        && status.show_id == transition.old_show_id
        && status.operation_id == transition.close_operation;
    let new_ids = controlled_close.then(|| (next_operation(), next_operation()));
    let mut plan = NavigationPlan::default();
    let expected_material = (active.material.sha256.as_str(), active.material.size);
    let participant = active.participants.get_mut(agent_id)?;
    if !apply_status(participant, status, kind, Some(expected_material)) {
        return Some(plan);
    }
    if !status.confirmed {
        // Неподтверждённое состояние не завершает Close/Open и не переводит
        // переход в Navigating.
        return Some(plan);
    }
    if status.phase != PresentationPhase::Idle {
        update_total(&mut active.total_slides, kind, participant, status);
    }
    let target = active.target_slide.index();
    let total = active.total_slides;
    let material = active.material.clone();
    let intent_seq = active.intent_seq;
    let transition = participant.display_transition.as_mut().expect("transition checked");
    if transition.phase == DisplayTransitionPhase::Failed {
        return Some(plan);
    }
    if let Some((new_show_id, open_operation)) = new_ids {
        participant.show_id = new_show_id;
        participant.phase = PresentationPhase::Preparing;
        participant.current_position = None;
        participant.actual_display_mode = None;
        participant.locally_closed = false;
        participant.pending = None;
        participant.inflight = None;
        participant.error = None;
        transition.begin_opening(new_show_id, open_operation, now);
        plan.transition_open.push(OpenCommand {
            agent_id: agent_id.into(),
            session_id: participant.session_id,
            show_id: new_show_id,
            operation_id: open_operation,
            intent_seq,
            file: material,
            display_mode: transition.desired,
            slide: target.filter(|_| transition.desired == DisplayMode::Pse),
            total_slides: total,
        });
        jlog!(
            "[ShowCoordinator] DISPLAY_OPEN agent={agent_id} old={} new={new_show_id} desired={:?} operation={open_operation}",
            transition.old_show_id,
            transition.desired
        );
        return Some(plan);
    }
    if status.phase == PresentationPhase::Idle
        && status.show_id == transition.old_show_id
        && matches!(
            transition.phase,
            DisplayTransitionPhase::Preparing | DisplayTransitionPhase::ClosingOld
        )
    {
        let close_identity = (transition.phase == DisplayTransitionPhase::ClosingOld)
            .then_some((transition.old_show_id, transition.close_operation));
        participant.locally_closed = true;
        participant.actual_display_mode = None;
        participant.pending = None;
        participant.inflight = None;
        participant.error = Some(
            "Локальный выход Agent во время переключения; новый режим не открыт".into(),
        );
        let error = participant.error.clone().expect("error assigned");
        transition.fail(error, now);
        if let Some((show_id, operation_id)) = close_identity {
            participant.cancel_presentation(status.session_id, show_id, operation_id);
        }
        jlog!("[ShowCoordinator] DISPLAY_LOCAL_EXIT agent={agent_id}");
        return Some(plan);
    }
    if status.phase == PresentationPhase::Failed {
        let operation_matches = match transition.phase {
            DisplayTransitionPhase::ClosingOld => {
                status.show_id == transition.old_show_id
                    && status.operation_id == transition.close_operation
            }
            DisplayTransitionPhase::OpeningNew => {
                status.show_id == transition.new_show_id
                    && status.operation_id == transition.open_operation
            }
            DisplayTransitionPhase::Navigating => {
                status.show_id == transition.new_show_id
                    && (status.operation_id == transition.open_operation
                        || Some(status.operation_id) == navigation_operation)
            }
            DisplayTransitionPhase::Preparing | DisplayTransitionPhase::Failed => true,
        };
        if !operation_matches {
            return Some(plan);
        }
        let error = status
            .error
            .clone()
            .unwrap_or_else(|| "переключение режима завершилось ошибкой".into());
        transition.fail(error.clone(), now);
        participant.error = Some(error);
        return Some(plan);
    }
    if status.phase == PresentationPhase::Idle && status.show_id == transition.new_show_id {
        let open_identity = (transition.new_show_id, transition.open_operation);
        participant.locally_closed = true;
        participant.pending = None;
        participant.inflight = None;
        participant.error = Some("Новый runtime закрыт до подтверждения режима".into());
        let error = participant.error.clone().expect("error assigned");
        transition.fail(error, now);
        participant.cancel_presentation(status.session_id, open_identity.0, open_identity.1);
        return Some(plan);
    }
    if status.phase == PresentationPhase::Shown
        && status.error.is_some()
        && status.focus != PresentationFocus::Unconfirmed
    {
        let error = status
            .error
            .clone()
            .unwrap_or_else(|| "показ нового runtime завершился ошибкой".into());
        transition.fail(error.clone(), now);
        participant.error = Some(error);
        return Some(plan);
    }
    if status.phase == PresentationPhase::Shown
        && status.show_id == transition.new_show_id
        && transition.phase == DisplayTransitionPhase::OpeningNew
        && status.operation_id != transition.open_operation
    {
        return Some(plan);
    }
    if status.phase == PresentationPhase::Shown && status.show_id == transition.new_show_id {
        let opened_as = transition.open_mode.unwrap_or(transition.desired);
        if status.display_mode != opened_as {
            // Не запускаем автоматический цикл повторных Open/Close.
            transition.fail(
                format!(
                    "Agent показал материал способом «{}» вместо запрошенного «{}»",
                    status.display_mode.label(),
                    opened_as.label()
                ),
                now,
            );
            participant.error = transition.error.clone();
            return Some(plan);
        }
        if transition.desired != opened_as {
            // Оператор успел выбрать другой режим, пока новый runtime открывался.
            transition.prepare_again(participant.show_id, now);
            transition.error = Some(
                "Режим изменён во время открытия; выполняется повторное переключение".into(),
            );
            participant.pending = None;
            participant.inflight = None;
            return Some(plan);
        }
        if transition.phase == DisplayTransitionPhase::OpeningNew {
            transition.begin_navigating();
            participant.error = None;
        }
        let synchronized = participant.current_position == target.map(ShowPosition::Indexed)
            && participant.pending.is_none()
            && participant.inflight.is_none();
        if transition.phase == DisplayTransitionPhase::Navigating && synchronized {
            participant.display_transition = None;
            participant.locally_closed = false;
            participant.error = None;
            jlog!("[ShowCoordinator] DISPLAY_SWITCHED agent={agent_id} mode={:?}", status.display_mode);
        }
    }
    Some(plan)
}
