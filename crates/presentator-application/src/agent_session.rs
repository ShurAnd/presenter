//! Состояние одного удалённого участника со стороны Controller.
//!
//! Объект изменяется только Application Runtime через ShowCoordinator. Сетевой
//! транспорт, конфигурация устройства и физические player resources здесь не
//! дублируются: Fleet передаёт наблюдения, а Supervisor на Agent владеет ресурсами.

use std::collections::{BTreeMap, VecDeque};
use std::time::Instant;

use presentator_core::material::{DisplayMode, ShowPosition};
use presentator_fleet::protocol::{
    FileMeta, MediaObjectStatus, PresentationFocus, PresentationPhase, PresentationStatus,
};

use crate::reconciliation::{
    ObservationConfidence, ObservedAgentState, ReconciliationCapabilities,
};

use super::show_coordinator::media::PendingMediaIntent;
use super::show_coordinator::{
    same_material, ActiveShow, DisplayTransition, NativeParticipantNavigation, ParticipantSeed,
    PendingSlide, RecoveryPhase, RecoveryState, SlideSyncState, VideoParticipantState,
    VideoRecovery,
};

/// Не более восьми одновременно ожидающих Open/Close на один логический показ.
/// Переполнение не вытесняет неподтверждённый terminal outcome.
pub(crate) const MAX_PENDING_PRESENTATIONS_PER_AGENT: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PendingPresentationKind {
    Open,
    Close,
}

#[derive(Clone, Debug)]
struct PendingPresentation {
    session_id: u64,
    show_id: u64,
    kind: PendingPresentationKind,
    result_deadline: Instant,
}

#[derive(Clone, Debug)]
pub(crate) struct ExpiredPresentation {
    pub agent_id: String,
    pub operation_id: u64,
    pub session_id: u64,
    pub show_id: u64,
    pub kind: PendingPresentationKind,
}

#[derive(Clone, Debug)]
pub struct AgentSession {
    pub agent_id: String,
    pub session_id: u64,
    pub show_id: u64,
    pub slide_sync: bool,
    /// Agent поддерживает право самостоятельной навигации председателя.
    pub chairman_control: bool,
    /// Agent подтверждает применение полномочий.
    pub chairman_ack: bool,
    pub interactive_intent: bool,
    pub chairman_explicit_input: bool,
    pub interactive_next: bool,
    pub interactive_previous: bool,
    pub interactive_go_to_slide: bool,
    pub native_trigger: bool,
    /// Agent поддерживает полномочия председателя для группового видео.
    pub chairman_video: bool,
    /// Agent принимает абсолютную групповую перемотку видео.
    pub video_seek: bool,
    /// Способ показа, выбранный для этого участника. Удалённые участники могут
    /// использовать Native или PSE; локальный Controller использует PSE.
    pub display_mode: DisplayMode,
    /// Фактический способ из последнего подтверждённого статуса Agent.
    pub actual_display_mode: Option<DisplayMode>,
    /// Управляемый переход Native ↔ PSE конкретного участника.
    pub display_transition: Option<DisplayTransition>,
    pub online: bool,
    /// Достоверность последнего observation отделена от наличия соединения.
    pub observation_confirmed: bool,
    pub phase: PresentationPhase,
    pub current_position: Option<ShowPosition>,
    /// 6.7.2: фактический шаг обычных анимаций Native PowerPoint.
    pub current_click: Option<i32>,
    pub current_click_count: Option<i32>,
    /// Фактическая semantic phase PSE, отделённая от PowerPoint ClickIndex.
    pub current_semantic_step: Option<i32>,
    pub current_semantic_step_count: Option<i32>,
    pub current_semantic_animation_running: Option<bool>,
    /// Agent поддерживает GoToClick/ClickIndex. Старые Agent — false.
    pub animation_sync: bool,
    /// Подтверждённые соответствия OOXML semantic step и Native ClickIndex
    /// для этого участника и материала. Числовые индексы движков не отождествляются.
    pub semantic_clicks: BTreeMap<(u32, i32), i32>,
    /// 7.6.4.4: Agent понимает абсолютный `GoToClick` без последовательных
    /// Next/Previous. Старые Agent получают безопасный последовательный fallback.
    pub absolute_click: bool,
    /// 6.6.4: Agent принимает прямое Native-действие Next/Previous.
    pub native_action: bool,
    /// 6.7.3: поддерживает управление встроенным медиа Native/PSE.
    pub embedded_media: bool,
    pub embedded_media_mute: bool,
    /// Подтверждённый список медиа текущего слайда; None — недоступен.
    pub current_media: Option<Vec<MediaObjectStatus>>,
    pub(crate) pending_media: VecDeque<PendingMediaIntent>,
    pub total_slides: Option<u32>,
    /// Клавиатурный фокус Agent — отдельное от синхронизации позиции состояние.
    pub focus: PresentationFocus,
    pub state_seq: u64,
    pub native_navigation: NativeParticipantNavigation,
    pub pending: Option<PendingSlide>,
    /// Последний реально отправленный переход: может ещё изменить позицию.
    pub inflight: Option<(u64, u32)>,
    /// Шаг последней отправленной команды; читается только при inflight.
    pub inflight_click: Option<i32>,
    /// Подтверждённое фактическое состояние может относиться к старому показу;
    /// `show_id` выше остаётся идентификатором желаемого показа.
    pub actual_show_id: Option<u64>,
    pub actual_material: Option<FileMeta>,
    /// Подтверждённый локальный выход не отменяет желаемый показ Controller.
    pub locally_closed: bool,
    pub recovery: Option<RecoveryState>,
    /// Отдельное восстановление VideoRuntime без слайдовой навигации.
    pub video_recovery: Option<VideoRecovery>,
    /// Типизированное состояние видео 6.4.2; для остальных форматов пусто.
    pub video: VideoParticipantState,
    /// Ошибка из последнего подтверждённого статуса показа. Отделена от
    /// предупреждений UI: Shown с такой ошибкой не считается синхронизированным.
    pub last_status_error: Option<String>,
    pub error: Option<String>,
    pending_presentations: BTreeMap<u64, PendingPresentation>,
}

impl AgentSession {
    pub(crate) fn new(seed: ParticipantSeed, display_mode: DisplayMode) -> Self {
        Self {
            agent_id: seed.agent_id,
            session_id: seed.session_id,
            show_id: seed.show_id,
            slide_sync: seed.slide_sync,
            chairman_control: seed.chairman_control,
            chairman_video: false,
            video_seek: false,
            chairman_ack: seed.chairman_ack,
            interactive_intent: false,
            chairman_explicit_input: false,
            interactive_next: false,
            interactive_previous: false,
            interactive_go_to_slide: false,
            native_trigger: false,
            display_mode,
            actual_display_mode: None,
            display_transition: None,
            online: true,
            observation_confirmed: false,
            phase: PresentationPhase::Preparing,
            current_position: None,
            current_click: None,
            current_click_count: None,
            current_semantic_step: None,
            current_semantic_step_count: None,
            current_semantic_animation_running: None,
            animation_sync: false,
            semantic_clicks: BTreeMap::new(),
            absolute_click: false,
            native_action: false,
            embedded_media: false,
            embedded_media_mute: false,
            current_media: None,
            pending_media: VecDeque::new(),
            total_slides: None,
            focus: PresentationFocus::NotApplicable,
            state_seq: 0,
            native_navigation: NativeParticipantNavigation::default(),
            pending: None,
            inflight: None,
            inflight_click: None,
            actual_show_id: None,
            actual_material: None,
            locally_closed: false,
            recovery: None,
            video_recovery: None,
            video: VideoParticipantState::default(),
            last_status_error: None,
            error: None,
            pending_presentations: BTreeMap::new(),
        }
    }

    pub(crate) fn track_presentation(
        &mut self,
        session_id: u64,
        show_id: u64,
        operation_id: u64,
        kind: PendingPresentationKind,
        result_deadline: Instant,
    ) -> Result<(), String> {
        if let Some(pending) = self.pending_presentations.get(&operation_id) {
            if pending.session_id == session_id
                && pending.show_id == show_id
                && pending.kind == kind
            {
                return Ok(());
            }
            return Err(format!(
                "OperationId {operation_id} уже принадлежит другой команде Agent {}",
                self.agent_id
            ));
        }
        if self.pending_presentations.len() >= MAX_PENDING_PRESENTATIONS_PER_AGENT {
            return Err(format!(
                "очередь подтверждений Agent {} заполнена ({MAX_PENDING_PRESENTATIONS_PER_AGENT})",
                self.agent_id
            ));
        }
        self.pending_presentations.insert(
            operation_id,
            PendingPresentation {
                session_id,
                show_id,
                kind,
                result_deadline,
            },
        );
        Ok(())
    }

    pub(crate) fn cancel_presentation(
        &mut self,
        session_id: u64,
        show_id: u64,
        operation_id: u64,
    ) -> bool {
        if self.pending_presentations.get(&operation_id).is_some_and(|pending| {
            pending.session_id == session_id && pending.show_id == show_id
        }) {
            self.pending_presentations.remove(&operation_id);
            return true;
        }
        false
    }

    #[cfg(test)]
    pub(crate) fn complete_presentation(&mut self, status: &PresentationStatus) -> bool {
        self.complete_presentation_for(status, None)
    }

    pub(crate) fn complete_presentation_for(
        &mut self,
        status: &PresentationStatus,
        expected_material: Option<(&str, u64)>,
    ) -> bool {
        if !status.confirmed {
            return false;
        }
        let Some(pending) = self.pending_presentations.get(&status.operation_id) else {
            return false;
        };
        if pending.session_id != status.session_id || pending.show_id != status.show_id {
            return false;
        }
        if let Some((sha256, size)) = expected_material {
            let material_required = status.phase == PresentationPhase::Shown || status.file.is_some();
            let material_matches = status.file.as_ref().is_some_and(|file| {
                file.size == size && file.sha256.eq_ignore_ascii_case(sha256)
            });
            if material_required && !material_matches {
                return false;
            }
        }
        let completed = match pending.kind {
            PendingPresentationKind::Open => matches!(
                status.phase,
                PresentationPhase::Shown | PresentationPhase::Failed | PresentationPhase::Idle
            ),
            PendingPresentationKind::Close => matches!(
                status.phase,
                PresentationPhase::Idle | PresentationPhase::Failed
            ),
        };
        if completed {
            self.pending_presentations.remove(&status.operation_id);
        }
        completed
    }

    pub(crate) fn reject_presentation(
        &mut self,
        session_id: u64,
        show_id: u64,
        operation_id: u64,
    ) -> Option<PendingPresentationKind> {
        let kind = self.pending_presentations.get(&operation_id).and_then(|pending| {
            (pending.session_id == session_id && pending.show_id == show_id)
                .then_some(pending.kind)
        });
        if kind.is_some() {
            self.pending_presentations.remove(&operation_id);
        }
        kind
    }

    pub(crate) fn expire_presentations(&mut self, now: Instant) -> Vec<ExpiredPresentation> {
        let expired: Vec<u64> = self
            .pending_presentations
            .iter()
            .filter(|(_, pending)| now >= pending.result_deadline)
            .map(|(operation_id, _)| *operation_id)
            .collect();
        expired
            .into_iter()
            .filter_map(|operation_id| {
                self.pending_presentations
                    .remove(&operation_id)
                    .map(|pending| ExpiredPresentation {
                        agent_id: self.agent_id.clone(),
                        operation_id,
                        session_id: pending.session_id,
                        show_id: pending.show_id,
                        kind: pending.kind,
                    })
            })
            .collect()
    }

    /// Новая авторизованная SessionId отзывает только сетевые ожидания старых
    /// сессий этого Agent. Observed resource, desired ShowId и recovery evidence
    /// остаются, чтобы reconnect не выдавал Unknown за Closed/Released.
    pub(crate) fn invalidate_stale_network_pending(&mut self, current_session_id: u64) -> usize {
        let before = self.pending_presentations.len();
        self.pending_presentations
            .retain(|_, pending| pending.session_id == current_session_id);
        before - self.pending_presentations.len()
    }

    pub(crate) fn clear_presentations(&mut self) {
        self.pending_presentations.clear();
    }

    pub(crate) fn matches_presentation(
        &self,
        session_id: u64,
        show_id: u64,
        operation_id: u64,
    ) -> bool {
        self.pending_presentations.get(&operation_id).is_some_and(|pending| {
            pending.session_id == session_id && pending.show_id == show_id
        })
    }

    pub(crate) fn pending_presentation_count(&self) -> usize {
        self.pending_presentations.len()
    }

    pub(crate) fn observed_state(&self, session_authority: bool) -> ObservedAgentState {
        let confidence = if !self.online {
            ObservationConfidence::Offline
        } else if !self.observation_confirmed {
            ObservationConfidence::Unconfirmed
        } else {
            match self.phase {
                PresentationPhase::Idle => ObservationConfidence::Known,
                PresentationPhase::Preparing | PresentationPhase::Starting | PresentationPhase::Closing => {
                    ObservationConfidence::Pending
                }
                PresentationPhase::Shown => ObservationConfidence::Confirmed,
                PresentationPhase::Failed => ObservationConfidence::Failed,
            }
        };
        let mut active_operations = Vec::with_capacity(4 + self.pending_presentations.len());
        active_operations.extend(self.pending_presentations.keys().copied());
        active_operations.extend(self.recovery.as_ref().and_then(|recovery| recovery.operation_id));
        active_operations.extend(self.video_recovery.as_ref().and_then(|recovery| recovery.operation_id));
        active_operations.extend(self.pending.as_ref().map(|pending| pending.operation_id));
        active_operations.extend(self.inflight.map(|(operation_id, _)| operation_id));
        active_operations.sort_unstable();
        active_operations.dedup();
        ObservedAgentState {
            agent_id: self.agent_id.clone(),
            session_id: self.session_id,
            session_authority,
            confidence,
            show_id: self.actual_show_id,
            material: self.actual_material.clone(),
            actual_display_mode: self.actual_display_mode,
            phase: self.phase,
            position: self.current_position,
            native_click: self.current_click,
            semantic_step: self.current_semantic_step,
            semantic_animation_running: self.current_semantic_animation_running,
            video: self.video.status.clone(),
            last_accepted_state_seq: self.state_seq,
            active_operations,
            error: self.last_status_error.clone().or_else(|| self.error.clone()),
            capabilities: ReconciliationCapabilities {
                absolute_position: self.slide_sync,
                absolute_native_click: self.animation_sync && self.absolute_click,
                display_transition: true,
            },
        }
    }

    pub fn state(&self, target: impl Into<ShowPosition>) -> SlideSyncState {
        let target = target.into();
        if !self.online {
            return SlideSyncState::Offline;
        }
        if let Some(transition) = &self.display_transition {
            return match transition.phase {
                super::show_coordinator::DisplayTransitionPhase::Failed => SlideSyncState::OutOfSync,
                _ => SlideSyncState::Pending,
            };
        }
        if let Some(recovery) = &self.recovery {
            match recovery.phase {
                RecoveryPhase::WaitingMaterial => return SlideSyncState::WaitingMaterial,
                RecoveryPhase::Failed => return SlideSyncState::RecoveryFailed,
                RecoveryPhase::Closing => {}
                _ => return SlideSyncState::Recovering,
            }
        }
        if self.phase == PresentationPhase::Shown
            && self
                .actual_display_mode
                .is_some_and(|actual| actual != self.display_mode)
        {
            return SlideSyncState::OutOfSync;
        }
        if self.phase == PresentationPhase::Shown && self.last_status_error.is_some() {
            return SlideSyncState::OutOfSync;
        }
        if target == ShowPosition::Single {
            return match self.phase {
                PresentationPhase::Preparing
                | PresentationPhase::Starting
                | PresentationPhase::Closing => SlideSyncState::Pending,
                PresentationPhase::Shown => match self.current_position {
                    Some(ShowPosition::Single) => SlideSyncState::Synchronized,
                    Some(_) => SlideSyncState::OutOfSync,
                    None => SlideSyncState::Unknown,
                },
                PresentationPhase::Idle | PresentationPhase::Failed => SlideSyncState::Unknown,
            };
        }
        if !self.slide_sync || target == ShowPosition::NotApplicable {
            return SlideSyncState::Unsupported;
        }

        match self.phase {
            PresentationPhase::Preparing
            | PresentationPhase::Starting
            | PresentationPhase::Closing => SlideSyncState::Pending,
            PresentationPhase::Shown => {
                if self.pending.as_ref().is_some_and(|pending| pending.error.is_some()) {
                    return SlideSyncState::OutOfSync;
                }
                if self.pending.is_some() || self.inflight.is_some() {
                    return SlideSyncState::Pending;
                }
                match self.current_position {
                    Some(current) if current == target => SlideSyncState::Synchronized,
                    Some(_) => SlideSyncState::OutOfSync,
                    None => SlideSyncState::Unknown,
                }
            }
            PresentationPhase::Idle | PresentationPhase::Failed => SlideSyncState::Unknown,
        }
    }

    /// Синхронизация участника с учётом идентичности активного мероприятия.
    /// Один номер слайда и режим не доказывают, что показан именно этот материал.
    pub fn state_in_group(&self, active: &ActiveShow) -> SlideSyncState {
        if self.phase == PresentationPhase::Shown {
            let material_ok = self.actual_material.as_ref().is_some_and(|file| {
                file.sha256.eq_ignore_ascii_case(&active.material.sha256)
                    && file.size == active.material.size
            });
            if self.actual_show_id != Some(self.show_id) || !material_ok {
                return SlideSyncState::OutOfSync;
            }
        }
        let state = self.state(active.target_slide);
        if state == SlideSyncState::Synchronized
            && active.local_ooxml
            && self.display_mode == DisplayMode::Native
        {
            if self.native_navigation.inflight.is_some() {
                return SlideSyncState::Pending;
            }
            if self.native_navigation.requires_reconciliation
                || self.native_navigation.visual_phase_unknown
            {
                return SlideSyncState::OutOfSync;
            }
            // Совпадение слайда не доказывает соответствие OOXML semantic step
            // и PowerPoint ClickIndex. Подробный per-Agent статус публикуется API.
            return SlideSyncState::Unknown;
        }
        if state == SlideSyncState::Synchronized
            && active.target_click.is_some()
            && self.animation_sync
            && self.display_mode == DisplayMode::Native
        {
            if let Some(slide) = active.target_slide.index() {
                if !self.position_matches(slide, active.target_click) {
                    return SlideSyncState::OutOfSync;
                }
            }
        }
        state
    }

    pub(crate) fn position_matches(&self, target_slide: u32, target_click: Option<i32>) -> bool {
        if self.current_position != Some(ShowPosition::Indexed(target_slide)) {
            return false;
        }
        match target_click {
            None => true,
            Some(-2) => {
                self.current_click.is_some() && self.current_click == self.current_click_count
            }
            Some(click) if self.display_mode == DisplayMode::Pse => {
                self.current_semantic_step == Some(click)
            }
            Some(click) => self.current_click == Some(click),
        }
    }

    pub(crate) fn needs_sync(&self, target_slide: u32, target_click: Option<i32>) -> bool {
        self.online
            && self.slide_sync
            && (!self.position_matches(target_slide, target_click)
                || self.inflight.is_some()
                || self.error.is_some()
                || self.pending.as_ref().is_some_and(|p| p.error.is_some()))
    }

    /// 7.6.4.4.1: нужна ли этому участнику именно доступная коррекция позиции.
    /// `None` — команда не нужна или runtime нельзя безопасно корректировать
    /// (Offline, не Shown, чужой материал, переключение режима). Неизвестная
    /// позиция не считается синхронизированной и требует абсолютной коррекции.
    pub(crate) fn sync_correction(
        &self,
        target: ShowPosition,
        material: &FileMeta,
        target_click: Option<i32>,
    ) -> Option<Option<i32>> {
        if !self.online
            || !self.slide_sync
            || self.phase != PresentationPhase::Shown
            || self.display_transition.is_some()
            || self.actual_show_id != Some(self.show_id)
            || !same_material(material, self.actual_material.as_ref())
        {
            return None;
        }
        let slide = target.index()?;
        let click_target = target_click
            .filter(|_| self.animation_sync && self.display_mode == DisplayMode::Native);
        let slide_ok = self.current_position == Some(ShowPosition::Indexed(slide));
        let click_ok = match click_target {
            None => true,
            Some(-2) => self.current_click.is_some() && self.current_click == self.current_click_count,
            Some(click) => self.current_click == Some(click),
        };
        if slide_ok && click_ok {
            return None;
        }
        let pending_correct = self.pending.as_ref().is_some_and(|pending| {
            pending.target_slide == slide
                && pending.target_click == click_target
                && pending.error.is_none()
        });
        let pending_failed = self
            .pending
            .as_ref()
            .is_some_and(|pending| pending.error.is_some());
        let inflight_correct = self.inflight.is_some_and(|(_, target_slide)| {
            target_slide == slide && (click_target.is_none() || self.inflight_click == click_target)
        });
        if pending_correct || (inflight_correct && !pending_failed) {
            return None;
        }
        Some(click_target)
    }

    /// Отправленный переход в другую позицию ещё может изменить слайд.
    pub(crate) fn conflicting_inflight(
        &self,
        target_slide: u32,
        target_click: Option<i32>,
    ) -> bool {
        self.inflight.is_some_and(|(_, target)| {
            target != target_slide
                || (target_click.is_some() && self.inflight_click != target_click)
        })
    }
}

#[cfg(test)]
mod tests;
