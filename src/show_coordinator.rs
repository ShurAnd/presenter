use crate::fleet::protocol::{FileMeta, PresentationPhase, PresentationStatus};
use std::collections::{BTreeMap, HashSet};
use std::time::{Duration, Instant};

pub const LOCAL_TARGET: &str = "controller-local";
const SLIDE_CONFIRM_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlideSyncState {
    Synchronized,
    OutOfSync,
    Pending,
    Unknown,
    Offline,
    Unsupported,
}

#[derive(Clone, Debug)]
pub struct ParticipantSeed {
    pub agent_id: String,
    pub session_id: u64,
    pub show_id: u64,
    pub slide_sync: bool,
}

#[derive(Clone, Debug)]
pub struct PendingSlide {
    pub operation_id: u64,
    pub target_slide: u32,
    pub sent: bool,
    pub accepted: bool,
    pub deadline: Instant,
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Participant {
    pub agent_id: String,
    pub session_id: u64,
    pub show_id: u64,
    pub slide_sync: bool,
    pub online: bool,
    pub phase: PresentationPhase,
    pub current_slide: Option<u32>,
    pub total_slides: Option<u32>,
    pub state_seq: u64,
    pub pending: Option<PendingSlide>,
    pub error: Option<String>,
}

impl Participant {
    fn new(seed: ParticipantSeed) -> Self {
        Self {
            agent_id: seed.agent_id,
            session_id: seed.session_id,
            show_id: seed.show_id,
            slide_sync: seed.slide_sync,
            online: true,
            phase: PresentationPhase::Preparing,
            current_slide: None,
            total_slides: None,
            state_seq: 0,
            pending: None,
            error: None,
        }
    }

    pub fn state(&self, target_slide: u32) -> SlideSyncState {
        if !self.online {
            return SlideSyncState::Offline;
        }
        if !self.slide_sync {
            return SlideSyncState::Unsupported;
        }
        if self.pending.is_some() {
            return SlideSyncState::Pending;
        }
        match self.current_slide {
            Some(current) if current == target_slide => SlideSyncState::Synchronized,
            Some(_) => SlideSyncState::OutOfSync,
            None => SlideSyncState::Unknown,
        }
    }

    fn needs_sync(&self, target_slide: u32) -> bool {
        self.online
            && self.slide_sync
            && (self.current_slide != Some(target_slide)
                || self.error.is_some()
                || self.pending.as_ref().is_some_and(|p| p.error.is_some()))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlideCommand {
    pub agent_id: String,
    pub session_id: u64,
    pub show_id: u64,
    pub operation_id: u64,
    pub slide_number: u32,
}

#[derive(Clone, Debug, Default)]
pub struct NavigationPlan {
    pub commands: Vec<SlideCommand>,
    pub local_target: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct ActiveShow {
    pub group_id: u64,
    pub material: FileMeta,
    pub participants: BTreeMap<String, Participant>,
    pub target_slide: u32,
    pub total_slides: Option<u32>,
}

#[derive(Clone, Debug, Default)]
pub struct StartPlan {
    pub close: Vec<SlideCommand>,
    pub close_local: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ShowCoordinator {
    selected_targets: HashSet<String>,
    local_selected: bool,
    active: Option<ActiveShow>,
}

impl ShowCoordinator {
    pub fn selected_targets(&self) -> &HashSet<String> {
        &self.selected_targets
    }

    pub fn local_selected(&self) -> bool {
        self.local_selected
    }

    pub fn set_local_selected(&mut self, selected: bool) {
        self.local_selected = selected;
    }

    pub fn set_target_selected(&mut self, agent_id: &str, selected: bool) {
        if selected {
            self.selected_targets.insert(agent_id.into());
        } else {
            self.selected_targets.remove(agent_id);
        }
    }

    pub fn select_all(&mut self, agent_ids: impl IntoIterator<Item = String>, selected: bool) {
        for id in agent_ids {
            self.set_target_selected(&id, selected);
        }
    }

    pub fn active(&self) -> Option<&ActiveShow> {
        self.active.as_ref()
    }

    pub fn start(&mut self, group_id: u64, material: FileMeta, seeds: Vec<ParticipantSeed>) -> StartPlan {
        let ids: HashSet<String> = seeds.iter().map(|seed| seed.agent_id.clone()).collect();
        let mut plan = StartPlan::default();
        if let Some(old) = self.active.take() {
            for (agent_id, participant) in old.participants {
                if !ids.contains(&agent_id) {
                    if agent_id == LOCAL_TARGET {
                        plan.close_local = true;
                    } else {
                        plan.close.push(SlideCommand {
                            agent_id: agent_id,
                            session_id: participant.session_id,
                            show_id: participant.show_id,
                            operation_id: 0,
                            slide_number: 0,
                        });
                    }
                }
            }
        }
        self.active = Some(ActiveShow {
            group_id,
            material,
            participants: seeds.into_iter().map(|seed| (seed.agent_id.clone(), Participant::new(seed))).collect(),
            target_slide: 1,
            total_slides: None,
        });
        plan
    }

    pub fn close_active(&mut self) -> StartPlan {
        let Some(old) = self.active.take() else { return StartPlan::default() };
        let mut plan = StartPlan::default();
        for (agent_id, participant) in old.participants {
            if agent_id == LOCAL_TARGET {
                plan.close_local = true;
            } else if participant.online {
                plan.close.push(SlideCommand {
                    agent_id: agent_id,
                    session_id: participant.session_id,
                    show_id: participant.show_id,
                    operation_id: 0,
                    slide_number: 0,
                });
            }
        }
        plan
    }

    pub fn next(&mut self, now: Instant, next_operation: &mut dyn FnMut() -> u64) -> Result<NavigationPlan, String> {
        let target = self.active.as_ref().ok_or("нет активной группы показа")?.target_slide;
        if self.active.as_ref().and_then(|a| a.total_slides).is_some_and(|total| target >= total) {
            return Err("достигнут последний слайд".into());
        }
        self.go_to(target.saturating_add(1), now, next_operation)
    }

    pub fn prev(&mut self, now: Instant, next_operation: &mut dyn FnMut() -> u64) -> Result<NavigationPlan, String> {
        let target = self.active.as_ref().ok_or("нет активной группы показа")?.target_slide;
        if target <= 1 {
            return Err("достигнут первый слайд".into());
        }
        self.go_to(target - 1, now, next_operation)
    }

    pub fn go_to(&mut self, number: u32, now: Instant, next_operation: &mut dyn FnMut() -> u64) -> Result<NavigationPlan, String> {
        let total = self.active.as_ref().and_then(|active| active.total_slides);
        if number == 0 || total.is_some_and(|total| number > total) {
            return Err("номер слайда вне допустимого диапазона".into());
        }
        self.change_target(number, false, now, next_operation)
    }

    pub fn synchronize(&mut self, now: Instant, next_operation: &mut dyn FnMut() -> u64) -> Result<NavigationPlan, String> {
        let number = self.active.as_ref().ok_or("нет активной группы показа")?.target_slide;
        self.change_target(number, true, now, next_operation)
    }

    fn change_target(
        &mut self,
        number: u32,
        only_out_of_sync: bool,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<NavigationPlan, String> {
        let active = self.active.as_mut().ok_or("нет активной группы показа")?;
        active.target_slide = number;
        let mut plan = NavigationPlan::default();
        for participant in active.participants.values_mut() {
            if participant.agent_id == LOCAL_TARGET {
                if participant.online && participant.current_slide != Some(number) {
                    participant.pending = Some(PendingSlide {
                        operation_id: 0,
                        target_slide: number,
                        sent: false,
                        accepted: false,
                        deadline: now + SLIDE_CONFIRM_TIMEOUT,
                        error: None,
                    });
                    plan.local_target = Some(number);
                }
                continue;
            }
            if !participant.online || !participant.slide_sync {
                continue;
            }
            if only_out_of_sync && !participant.needs_sync(number) {
                continue;
            }
            if !only_out_of_sync && participant.pending.is_none() && participant.current_slide == Some(number) {
                continue;
            }
            if participant.pending.as_ref().is_some_and(|pending| pending.target_slide == number && pending.error.is_none()) {
                continue;
            }
            let operation_id = next_operation();
            participant.pending = Some(PendingSlide {
                operation_id,
                target_slide: number,
                sent: false,
                accepted: false,
                deadline: now + SLIDE_CONFIRM_TIMEOUT,
                error: None,
            });
            if participant.phase == PresentationPhase::Shown {
                send_pending(participant, &mut plan);
            }
        }
        Ok(plan)
    }

    pub fn on_status(&mut self, agent_id: &str, status: &PresentationStatus, _now: Instant) -> NavigationPlan {
        let mut plan = NavigationPlan::default();
        let Some(active) = self.active.as_mut() else { return plan };
        if active.material.sha256 != status.file.as_ref().map(|file| file.sha256.clone()).unwrap_or_default() {
            return plan;
        }
        let Some(participant) = active.participants.get_mut(agent_id) else { return plan };
        if participant.show_id != status.show_id || participant.session_id != status.session_id {
            return plan;
        }
        if status.state_seq != 0 && participant.state_seq > status.state_seq {
            return plan;
        }
        participant.state_seq = status.state_seq.max(participant.state_seq);
        participant.phase = status.phase;
        participant.online = status.confirmed;
        participant.current_slide = status.current_slide;
        participant.total_slides = status.total_slides;
        participant.error = status.error.clone();
        if let Some(total) = status.total_slides {
            if active.total_slides.is_some_and(|current| current != total) {
                participant.error = Some("количество слайдов на устройствах не совпадает".into());
            } else {
                active.total_slides = Some(total);
            }
        }
        if let Some(pending) = participant.pending.as_mut() {
            if pending.operation_id == status.operation_id {
                pending.accepted = true;
                if status.current_slide == Some(pending.target_slide) {
                    participant.pending = None;
                }
            }
        }
        if participant.phase == PresentationPhase::Shown {
            if participant.pending.is_some() {
                send_pending(participant, &mut plan);
            }
        } else if matches!(participant.phase, PresentationPhase::Idle | PresentationPhase::Closing) {
            participant.pending = None;
        }
        plan
    }

    pub fn on_local_position(&mut self, current_slide: Option<u32>, total_slides: Option<u32>, now: Instant) {
        let Some(active) = self.active.as_mut() else { return };
        let Some(local) = active.participants.get_mut(LOCAL_TARGET) else { return };
        local.current_slide = current_slide;
        local.total_slides = total_slides;
        local.online = true;
        if let Some(total) = total_slides {
            active.total_slides = Some(total);
        }
        if local.pending.as_ref().is_some_and(|pending| pending.target_slide == current_slide.unwrap_or(0)) {
            local.pending = None;
        } else if local.pending.as_ref().is_some_and(|pending| now >= pending.deadline) {
            local.pending = None;
            local.error = Some("локальная позиция PowerPoint не подтверждена".into());
        }
    }

    pub fn on_reject(&mut self, agent_id: &str, session_id: u64, operation_id: u64, error: String) {
        let Some(active) = self.active.as_mut() else { return };
        let Some(participant) = active.participants.get_mut(agent_id) else { return };
        if participant.session_id != session_id {
            return;
        }
        if let Some(pending) = participant.pending.as_mut() {
            if pending.operation_id == operation_id {
                pending.error = Some(error);
            }
        }
    }

    pub fn on_offline(&mut self, agent_id: &str, session_id: u64) {
        let Some(active) = self.active.as_mut() else { return };
        let Some(participant) = active.participants.get_mut(agent_id) else { return };
        if participant.session_id != session_id {
            return;
        }
        participant.online = false;
        if let Some(pending) = participant.pending.as_mut() {
            pending.error = Some("соединение прервано до подтверждения перехода".into());
        }
    }

    pub fn expire(&mut self, now: Instant) {
        let Some(active) = self.active.as_mut() else { return };
        for participant in active.participants.values_mut() {
            if let Some(pending) = participant.pending.as_mut() {
                if now >= pending.deadline && pending.error.is_none() {
                    pending.error = Some(if pending.accepted {
                        "фактическая позиция не подтверждена вовремя".into()
                    } else {
                        "Agent не подтвердил приём перехода".into()
                    });
                }
            }
        }
    }

    pub fn sync_summary(&self) -> Option<(usize, usize)> {
        let active = self.active.as_ref()?;
        let total = active.participants.len();
        let synced = active
            .participants
            .values()
            .filter(|participant| participant.state(active.target_slide) == SlideSyncState::Synchronized)
            .count();
        Some((synced, total))
    }
}

fn send_pending(participant: &mut Participant, plan: &mut NavigationPlan) {
    let Some(pending) = participant.pending.as_mut() else { return };
    if pending.sent || participant.phase != PresentationPhase::Shown || !participant.online {
        return;
    }
    if participant.current_slide == Some(pending.target_slide) {
        participant.pending = None;
        return;
    }
    pending.sent = true;
    pending.accepted = false;
    plan.commands.push(SlideCommand {
        agent_id: participant.agent_id.clone(),
        session_id: participant.session_id,
        show_id: participant.show_id,
        operation_id: pending.operation_id,
        slide_number: pending.target_slide,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file() -> FileMeta {
        FileMeta { sha256: "a".repeat(64), size: 1, name: "deck.pptx".into() }
    }

    fn seed(id: &str, show_id: u64) -> ParticipantSeed {
        ParticipantSeed { agent_id: id.into(), session_id: 1, show_id, slide_sync: true }
    }

    fn coordinator(two: bool) -> ShowCoordinator {
        let mut c = ShowCoordinator::default();
        let mut seeds = vec![seed("a", 10)];
        if two { seeds.push(seed("b", 20)); }
        c.start(1, file(), seeds);
        c
    }

    fn status(show_id: u64, slide: u32, operation: u64, seq: u64) -> PresentationStatus {
        let mut status = PresentationStatus::idle();
        status.session_id = 1;
        status.show_id = show_id;
        status.operation_id = operation;
        status.phase = PresentationPhase::Shown;
        status.current_slide = Some(slide);
        status.total_slides = Some(10);
        status.state_seq = seq;
        status.file = Some(file());
        status
    }

    #[test]
    fn selection_is_independent_from_active_participants_and_new_agents() {
        let mut c = coordinator(true);
        c.set_target_selected("c", true);
        assert_eq!(c.active().unwrap().participants.len(), 2);
        assert!(!c.active().unwrap().participants.contains_key("c"));
        let plan = c.start(2, file(), vec![seed("a", 30)]);
        assert_eq!(plan.close.len(), 1);
        assert_eq!(plan.close[0].agent_id, "b");
    }

    #[test]
    fn next_prev_and_absolute_navigation_use_target_not_actual_position() {
        let mut c = coordinator(true);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &status(20, 2, 0, 1), now);
        let mut id = 100;
        let mut next = || { id += 1; id };
        let plan = c.next(now, &mut next).unwrap();
        assert_eq!(plan.commands.len(), 1, "уже подтверждённый слайд не требует COM");
        assert_eq!(plan.commands[0].slide_number, 2);
        assert_eq!(plan.commands[0].agent_id, "a");
        c.on_status("b", &status(20, 2, 101, 2), now);
        let plan = c.next(now, &mut next).unwrap();
        assert_eq!(plan.commands.len(), 2);
        assert!(plan.commands.iter().all(|command| command.slide_number == 3));
        let plan = c.prev(now, &mut next).unwrap();
        assert!(plan.commands.iter().all(|command| command.slide_number == 2));
        assert!(c.go_to(0, now, &mut next).is_err());
        assert!(c.go_to(11, now, &mut next).is_err());
    }

    #[test]
    fn missed_transition_is_repaired_by_absolute_next_or_manual_sync() {
        let mut c = coordinator(true);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &status(20, 1, 0, 1), now);
        let mut id = 0;
        let mut next = || { id += 1; id };
        let plan = c.next(now, &mut next).unwrap();
        assert_eq!(plan.commands.len(), 2);
        c.on_status("a", &status(10, 2, 1, 2), now);
        assert_eq!(c.sync_summary(), Some((1, 2)));
        c.expire(now + Duration::from_secs(6));
        let plan = c.synchronize(now + Duration::from_secs(6), &mut next).unwrap();
        assert_eq!(plan.commands.len(), 1);
        assert_eq!(plan.commands[0].agent_id, "b");
        assert_eq!(plan.commands[0].slide_number, 2);
        c.on_status("b", &status(20, 2, plan.commands[0].operation_id, 3), now);
        assert_eq!(c.sync_summary(), Some((2, 2)));
        let plan = c.next(now, &mut next).unwrap();
        assert!(plan.commands.iter().all(|command| command.slide_number == 3));
    }

    #[test]
    fn local_agent_change_does_not_drive_other_agent() {
        let mut c = coordinator(true);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &status(20, 1, 0, 1), now);
        c.on_status("a", &status(10, 4, 0, 2), now);
        assert_eq!(c.active().unwrap().target_slide, 1);
        assert_eq!(c.active().unwrap().participants["b"].current_slide, Some(1));
        assert_eq!(c.sync_summary(), Some((1, 2)));
    }

    #[test]
    fn rapid_navigation_keeps_latest_target_and_stale_operation_does_not_complete_it() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        let mut id = 0;
        let mut next = || { id += 1; id };
        for target in 2..=5 {
            c.go_to(target, now, &mut next).unwrap();
        }
        let pending = c.active().unwrap().participants["a"].pending.as_ref().unwrap();
        assert_eq!(pending.target_slide, 5);
        let operation = pending.operation_id;
        c.on_status("a", &status(10, 3, operation - 1, 2), now);
        assert!(c.active().unwrap().participants["a"].pending.is_some());
        c.on_status("a", &status(10, 5, operation, 3), now);
        assert!(c.active().unwrap().participants["a"].pending.is_none());
    }

    #[test]
    fn starting_defers_navigation_and_close_cancels_it() {
        let mut c = coordinator(false);
        let now = Instant::now();
        let mut id = 0;
        let mut next = || { id += 1; id };
        assert!(c.go_to(3, now, &mut next).unwrap().commands.is_empty());
        let plan = c.on_status("a", &status(10, 1, 0, 1), now);
        assert_eq!(plan.commands.len(), 1);
        assert_eq!(plan.commands[0].slide_number, 3);
        c.go_to(4, now, &mut next).unwrap();
        let close = c.close_active();
        assert_eq!(close.close.len(), 1);
        assert!(c.active.is_none());
    }

    #[test]
    fn late_timeout_offline_reconnect_and_capability_are_explicit() {
        let mut c = coordinator(true);
        let now = Instant::now();
        let mut id = 0;
        let mut next = || { id += 1; id };
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &status(20, 1, 0, 1), now);
        c.next(now, &mut next).unwrap();
        c.expire(now + Duration::from_secs(6));
        assert!(c.active().unwrap().participants["a"].pending.as_ref().unwrap().error.is_some());
        c.on_offline("a", 1);
        assert_eq!(c.active().unwrap().participants["a"].state(2), SlideSyncState::Offline);
        c.on_reject("b", 1, 2, "bad slide".into());
        assert!(c.active().unwrap().participants["b"].pending.as_ref().unwrap().error.is_some());
        c.active.as_mut().unwrap().participants.get_mut("b").unwrap().slide_sync = false;
        assert_eq!(c.active().unwrap().participants["b"].state(2), SlideSyncState::Unsupported);
    }

    #[test]
    fn unknown_position_and_wrong_show_or_material_are_not_replaced() {
        let mut c = coordinator(false);
        let now = Instant::now();
        let mut unknown = status(10, 1, 0, 1);
        unknown.current_slide = None;
        c.on_status("a", &unknown, now);
        assert_eq!(c.active().unwrap().participants["a"].state(1), SlideSyncState::Unknown);
        c.on_status("a", &status(99, 3, 0, 2), now);
        assert_eq!(c.active().unwrap().participants["a"].current_slide, None);
        let mut other = status(10, 3, 0, 2);
        other.file = Some(FileMeta { sha256: "b".repeat(64), size: 1, name: "other.pptx".into() });
        c.on_status("a", &other, now);
        assert_eq!(c.active().unwrap().participants["a"].current_slide, None);
    }
}
