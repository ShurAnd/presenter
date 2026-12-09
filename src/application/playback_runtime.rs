//! Application-owned local playback lifecycle.
//!
//! The GUI/platform adapter owns COM/HWND/PDFium/mpv/GPU resources. This
//! runtime owns the decisions: which material should be open, which generation
//! it has, when to hand off from closing A to pending B, and when a completion
//! is too old to be trusted.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{SyncSender, TrySendError};
use std::time::{Duration, Instant};

use crate::fleet::protocol::FileMeta;
use crate::material::MaterialKind;

use super::effects::{
    mark_effect_cancelled, next_effect_id, CancelledEffectSet, EffectId, EffectStatus,
    PlatformEffect, PlatformEffectResult,
};
use super::material_snapshot::{MaterialSnapshot, MaterialView};
use super::playback::{
    EngineGeneration, LocalEngineObservation, PlaybackCommand, PlaybackLifecycleSnapshot,
    PlaybackPhase, PlaybackPosition,
};
use super::show::ShowSnapshot;

const OPEN_DEADLINE: Duration = Duration::from_secs(120);
const CLOSE_DEADLINE: Duration = Duration::from_secs(45);
const CONTROL_DEADLINE: Duration = Duration::from_secs(5);
const MAX_PENDING_EFFECTS: usize = 32;

static NEXT_GENERATION: AtomicU64 = AtomicU64::new(1);

fn next_generation() -> EngineGeneration {
    EngineGeneration(NEXT_GENERATION.fetch_add(1, Ordering::SeqCst).max(1))
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct EngineIdentity {
    group_id: u64,
    material_id: Option<u64>,
    file: FileMeta,
    kind: MaterialKind,
    path: PathBuf,
    total_hint: Option<u32>,
    standalone: bool,
}

impl EngineIdentity {
    fn same_content(&self, other: &Self) -> bool {
        self.group_id == other.group_id
            && self.standalone == other.standalone
            && self.kind == other.kind
            && self.file.sha256.eq_ignore_ascii_case(&other.file.sha256)
    }
}

#[derive(Clone, Debug)]
struct OpenIntent {
    identity: EngineIdentity,
    target: PlaybackPosition,
    /// Назначается application lifecycle при постановке в pending.
    generation: Option<EngineGeneration>,
}

#[derive(Clone, Debug)]
struct EngineLease {
    identity: EngineIdentity,
    generation: EngineGeneration,
    phase: PlaybackPhase,
    target: PlaybackPosition,
}

#[derive(Clone, Debug)]
struct ClosingLease {
    identity: EngineIdentity,
    generation: EngineGeneration,
    deadline: Instant,
    unconfirmed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct OpenSuppression {
    group_id: u64,
    material_sha256: String,
    standalone: bool,
}

impl OpenSuppression {
    fn matches(&self, identity: &EngineIdentity) -> bool {
        self.group_id == identity.group_id
            && self.standalone == identity.standalone
            && self
                .material_sha256
                .eq_ignore_ascii_case(&identity.file.sha256)
    }
}

#[derive(Clone, Debug)]
struct PendingPlaybackEffect {
    generation: EngineGeneration,
    kind: &'static str,
    deadline: Instant,
}

pub(crate) struct PlaybackRuntime {
    effects: SyncSender<PlatformEffect>,
    cancelled_effects: CancelledEffectSet,
    current: Option<EngineLease>,
    pending_open: Option<OpenIntent>,
    closing: Option<ClosingLease>,
    standalone: Option<OpenIntent>,
    suppression: Option<OpenSuppression>,
    enabled: bool,
    retired: usize,
    pending_effects: BTreeMap<EffectId, PendingPlaybackEffect>,
    last_error: Option<String>,
    last_effect_status: Option<String>,
    dirty: bool,
}

impl PlaybackRuntime {
    pub(crate) fn new(
        effects: SyncSender<PlatformEffect>,
        cancelled_effects: CancelledEffectSet,
    ) -> Self {
        Self {
            effects,
            cancelled_effects,
            current: None,
            pending_open: None,
            closing: None,
            standalone: None,
            suppression: None,
            enabled: true,
            retired: 0,
            pending_effects: BTreeMap::new(),
            last_error: None,
            last_effect_status: None,
            dirty: true,
        }
    }

    pub(crate) fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    pub(crate) fn snapshot(&self) -> PlaybackLifecycleSnapshot {
        let (generation, phase, group_id, sha, kind, standalone) =
            if let Some(closing) = self.closing.as_ref() {
                (
                    closing.generation,
                    if closing.unconfirmed {
                        PlaybackPhase::Unconfirmed
                    } else {
                        PlaybackPhase::Closing
                    },
                    closing.identity.group_id,
                    closing.identity.file.sha256.clone(),
                    Some(closing.identity.kind),
                    closing.identity.standalone,
                )
            } else if let Some(current) = self.current.as_ref() {
                (
                    current.generation,
                    current.phase,
                    current.identity.group_id,
                    current.identity.file.sha256.clone(),
                    Some(current.identity.kind),
                    current.identity.standalone,
                )
            } else if let Some(pending) = self.pending_open.as_ref() {
                (
                    EngineGeneration(0),
                    PlaybackPhase::Preparing,
                    pending.identity.group_id,
                    pending.identity.file.sha256.clone(),
                    Some(pending.identity.kind),
                    pending.identity.standalone,
                )
            } else {
                (EngineGeneration(0), PlaybackPhase::Idle, 0, String::new(), None, false)
            };
        PlaybackLifecycleSnapshot {
            generation,
            phase,
            group_id,
            material_sha256: sha,
            kind,
            standalone,
            pending_open: self.pending_open.is_some(),
            pending_generation: self.pending_open.as_ref().and_then(|pending| pending.generation),
            closing: self.closing.is_some(),
            suppressed: self.suppression.is_some(),
            retired: self.retired,
            error: self.last_error.clone(),
            last_effect_status: self.last_effect_status.clone(),
        }
    }

    pub(crate) fn command(
        &mut self,
        command: PlaybackCommand,
        show: &ShowSnapshot,
        materials: &MaterialSnapshot,
    ) -> Result<(), String> {
        match command {
            PlaybackCommand::OpenStandalone { item_id } => {
                if !self.enabled {
                    return Err("локальный показ оператора отключён".into());
                }
                if show.active().is_some() {
                    return Err("во время группового показа самостоятельный показ недоступен".into());
                }
                let Some(material) = materials.get(item_id) else {
                    return Err("материал самостоятельного показа не найден".into());
                };
                let intent = self.standalone_intent(material)?;
                self.suppression = None;
                self.standalone = Some(intent.clone());
                self.ensure_open(intent, Instant::now());
                self.dirty = true;
                Ok(())
            }
            PlaybackCommand::Step { action } => {
                let current = self.active_control_lease(show, None)?;
                let (generation, group_id, material_sha256, kind) = (
                    current.generation,
                    current.identity.group_id,
                    current.identity.file.sha256.clone(),
                    current.identity.kind,
                );
                let id = next_effect_id();
                let effect = PlatformEffect::LocalStep {
                    id,
                    generation: generation.0,
                    group_id,
                    material_sha256,
                    kind,
                    action,
                    expires_at: Instant::now() + CONTROL_DEADLINE,
                };
                self.push_local_control_effect(id, generation, "local_step", effect)
            }
            PlaybackCommand::VideoControl { control } => {
                let current = self.active_control_lease(show, Some(MaterialKind::Video))?;
                let (generation, group_id, material_sha256) = (
                    current.generation,
                    current.identity.group_id,
                    current.identity.file.sha256.clone(),
                );
                let id = next_effect_id();
                let effect = PlatformEffect::LocalVideoControl {
                    id,
                    generation: generation.0,
                    group_id,
                    material_sha256,
                    control,
                    expires_at: Instant::now() + CONTROL_DEADLINE,
                };
                self.push_local_control_effect(id, generation, "local_video_control", effect)
            }
            PlaybackCommand::ReopenCurrent => {
                self.suppression = None;
                let standalone = self.standalone.clone();
                self.standalone = None;
                if let Some(active) = show.active() {
                    if !active.closing {
                        if let Some(intent) = self.active_intent(active, materials)? {
                            self.queue_pending(intent);
                        }
                    }
                } else if let Some(intent) = standalone {
                    self.standalone = Some(intent.clone());
                    self.queue_pending(intent);
                }
                if self.current.is_some() {
                    self.request_close("reopen", Instant::now());
                }
                self.try_open_pending(Instant::now());
                self.dirty = true;
                Ok(())
            }
            PlaybackCommand::SetEnabled(enabled) => {
                self.enabled = enabled;
                if enabled {
                    self.suppression = None;
                }
                if !enabled {
                    self.standalone = None;
                    self.pending_open = None;
                    self.request_close("operator_show_disabled", Instant::now());
                } else if let Some(active) = show.active() {
                    if !active.closing {
                        if let Some(intent) = self.active_intent(active, materials)? {
                            self.ensure_open(intent, Instant::now());
                        }
                    }
                }
                self.dirty = true;
                Ok(())
            }
            PlaybackCommand::CloseCurrent { reason } => {
                // Явный CloseCurrent удерживает ту же identity от
                // самопроизвольного повторного open со стороны tick.
                if let Some(identity) = self
                    .current
                    .as_ref()
                    .map(|current| &current.identity)
                    .or_else(|| self.pending_open.as_ref().map(|pending| &pending.identity))
                {
                    self.suppression = Some(OpenSuppression {
                        group_id: identity.group_id,
                        material_sha256: identity.file.sha256.clone(),
                        standalone: identity.standalone,
                    });
                }
                self.standalone = None;
                self.pending_open = None;
                self.request_close(&reason, Instant::now());
                self.dirty = true;
                Ok(())
            }
        }
    }

    pub(crate) fn tick(
        &mut self,
        now: Instant,
        show: &ShowSnapshot,
        materials: &MaterialSnapshot,
        controller: bool,
    ) {
        self.expire_effects(now);
        if !controller {
            self.standalone = None;
            self.pending_open = None;
            self.request_close("agent_mode", now);
            return;
        }
        if !self.enabled {
            if self.current.is_some() && self.closing.is_none() {
                self.pending_open = None;
                self.request_close("operator_show_disabled", now);
            }
            return;
        }
        if let Some(closing) = self.closing.as_mut() {
            if !closing.unconfirmed && now >= closing.deadline {
                closing.unconfirmed = true;
                self.last_error = Some(format!(
                    "закрытие локального движка generation={} не подтверждено; ресурс остаётся retired",
                    closing.generation.0
                ));
                self.last_effect_status = Some("close: unconfirmed".into());
                self.dirty = true;
            }
        }
        if let Some(active) = show.active() {
            if active.closing {
                self.standalone = None;
                self.pending_open = None;
                if self.current.is_some() {
                    self.request_close("show_closing", now);
                }
                return;
            }
            match self.active_intent(active, materials) {
                Ok(Some(intent)) => {
                    self.standalone = None;
                    if self.suppression_matches(&intent.identity) {
                        if self.current.is_some() && self.closing.is_none() {
                            self.request_close("close_current", now);
                        }
                        return;
                    }
                    self.suppression = None;
                    self.ensure_open(intent, now);
                }
                Ok(None) => {}
                Err(error) => {
                    if self.last_error.as_deref() != Some(error.as_str()) {
                        self.last_error = Some(error);
                        self.dirty = true;
                    }
                }
            }
        } else if let Some(intent) = self.standalone.clone() {
            if self.suppression_matches(&intent.identity) {
                if self.current.is_some() && self.closing.is_none() {
                    self.request_close("close_current", now);
                }
                return;
            }
            self.suppression = None;
            self.ensure_open(intent, now);
        } else if self.current.is_some() || self.pending_open.is_some() {
            self.pending_open = None;
            self.request_close("no_active_show", now);
        }
        self.try_open_pending(now);
    }

    pub(crate) fn observe_local_engine(&mut self, observation: &LocalEngineObservation) {
        let generation = observation.generation;
        if let Some(closing) = self.closing.as_ref() {
            if closing.generation == generation {
                match observation.phase {
                    PlaybackPhase::Idle => {
                        self.retired = self.retired.saturating_add(1);
                        self.closing = None;
                        self.pending_effects.retain(|_, pending| {
                            pending.generation != generation || pending.kind != "local_close"
                        });
                        self.last_error = None;
                        self.last_effect_status = Some("close: confirmed".into());
                        self.dirty = true;
                        self.try_open_pending(Instant::now());
                    }
                    PlaybackPhase::Closing => {}
                    PlaybackPhase::Failed => {
                        self.last_error = Some("локальный движок не подтвердил освобождение".into());
                        self.dirty = true;
                    }
                    _ => {}
                }
                return;
            }
        }
        let Some(current) = self.current.as_mut() else {
            return;
        };
        if current.generation != generation {
            return;
        }
        match observation.phase {
            PlaybackPhase::Opening => current.phase = PlaybackPhase::Opening,
            PlaybackPhase::Active => {
                current.phase = PlaybackPhase::Active;
                current.target = observation.position.unwrap_or(current.target);
                self.pending_effects.retain(|_, pending| {
                    pending.generation != generation || pending.kind != "local_open"
                });
                self.last_effect_status = Some("local_open: completed".into());
            }
            PlaybackPhase::Closing => current.phase = PlaybackPhase::Closing,
            PlaybackPhase::Idle => {
                self.current = None;
                self.pending_effects.retain(|_, pending| {
                    pending.generation != generation || pending.kind != "local_open"
                });
                self.last_effect_status = Some("local_engine: idle".into());
            }
            PlaybackPhase::Failed | PlaybackPhase::Unconfirmed => {
                current.phase = observation.phase;
                self.last_error = Some("локальный движок сообщил об ошибке".into());
            }
            PlaybackPhase::Preparing => current.phase = PlaybackPhase::Preparing,
        }
        self.dirty = true;
    }

    pub(crate) fn complete_effect(&mut self, result: &PlatformEffectResult) {
        let Some(pending) = self.pending_effects.get(&result.id).cloned() else {
            return;
        };
        // Identity результата проверяется до удаления pending effect.
        if result.generation != pending.generation.0 {
            self.last_effect_status = Some(format!(
                "{}: ignored (result generation {})",
                pending.kind, result.generation
            ));
            self.dirty = true;
            return;
        }
        self.pending_effects.remove(&result.id);
        match result.status {
            EffectStatus::Failed | EffectStatus::Cancelled | EffectStatus::Unconfirmed => {
                self.last_error = result
                    .error
                    .clone()
                    .or_else(|| Some(format!("{}: {}", pending.kind, result.status.label())));
                self.last_effect_status = Some(format!(
                    "{}: {}",
                    pending.kind,
                    result.status.label()
                ));
                if pending.kind == "local_open" {
                    if self
                        .current
                        .as_ref()
                        .is_some_and(|current| current.generation == pending.generation)
                    {
                        self.current.as_mut().expect("checked").phase = PlaybackPhase::Failed;
                    }
                }
                self.dirty = true;
            }
            EffectStatus::Dispatched => {
                self.last_effect_status = Some(format!("{}: dispatched", pending.kind));
                self.pending_effects.insert(result.id, pending);
                self.dirty = true;
            }
            EffectStatus::Queued => {
                self.pending_effects.insert(result.id, pending);
            }
            EffectStatus::Completed => {
                self.last_effect_status = Some(format!("{}: completed", pending.kind));
                self.dirty = true;
            }
        }
    }

    pub(crate) fn shutdown(&mut self) -> crate::application::playback::PlaybackShutdownReport {
        let pending_open_cancelled = self.pending_open.take().is_some();
        self.standalone = None;
        let open_ids: Vec<EffectId> = self
            .pending_effects
            .iter()
            .filter(|(_, pending)| pending.kind == "local_open")
            .map(|(id, _)| *id)
            .collect();
        for id in open_ids {
            mark_effect_cancelled(&self.cancelled_effects, id);
        }
        let had_current = self.current.take().is_some();
        let had_closing = self.closing.take().is_some();
        if had_current || had_closing {
            // Adapter освобождает ресурс в своём ShutdownBarrier. Отправка
            // Close не считается подтверждённым освобождением.
            self.retired = self.retired.saturating_add(1);
            self.last_error =
                Some("playback shutdown: освобождение движка не подтверждено".into());
            self.last_effect_status = Some("shutdown: active/closing retired".into());
        }
        let pending_effects_cancelled = self.pending_effects.len();
        for (_, pending) in std::mem::take(&mut self.pending_effects) {
            self.last_effect_status = Some(format!("{}: cancelled (shutdown)", pending.kind));
        }
        self.dirty = true;
        crate::application::playback::PlaybackShutdownReport {
            pending_open_cancelled,
            active_retired: had_current,
            closing_retired: had_closing,
            pending_effects_cancelled,
            confirmed_retired: self.retired,
            unconfirmed: had_current || had_closing || pending_effects_cancelled > 0,
            last_error: self.last_error.clone(),
        }
    }

    fn active_intent(
        &self,
        active: &ShowSnapshot,
        materials: &MaterialSnapshot,
    ) -> Result<Option<OpenIntent>, String> {
        let Some(kind) = active.kind else { return Ok(None) };
        let Some(material) = materials
            .materials
            .iter()
            .find(|material| {
                material
                    .sha256
                    .as_deref()
                    .is_some_and(|sha| sha.eq_ignore_ascii_case(&active.material.sha256))
                    && material.src.is_file()
            })
        else {
            return Err("источник активного материала не найден в MaterialService".into());
        };
        Ok(Some(OpenIntent {
            identity: EngineIdentity {
                group_id: active.group_id,
                material_id: Some(material.id),
                file: active.material.clone(),
                kind,
                path: material.src.clone(),
                total_hint: active.total_slides,
                standalone: false,
            },
            target: active.playback.desired,
            generation: None,
        }))
    }

    fn standalone_intent(&self, material: &MaterialView) -> Result<OpenIntent, String> {
        if !material.ready() {
            return Err("материал самостоятельного показа не готов".into());
        }
        let file = material
            .file_meta()
            .ok_or_else(|| "у материала нет проверенной identity".to_string())?;
        let path = material.src.clone();
        if !path.is_file() {
            return Err("файл самостоятельного показа недоступен".into());
        }
        let kind = material.kind;
        let target = PlaybackPosition {
            slide: (kind == MaterialKind::PowerPoint || kind == MaterialKind::Pdf).then_some(1),
            click: (kind == MaterialKind::PowerPoint).then_some(0),
            click_count: None,
        };
        Ok(OpenIntent {
            identity: EngineIdentity {
                group_id: 0,
                material_id: Some(material.id),
                file,
                kind,
                path,
                total_hint: (kind == MaterialKind::PowerPoint || kind == MaterialKind::Pdf)
                    .then_some(material.pages as u32)
                    .filter(|pages| *pages > 0),
                standalone: true,
            },
            target,
            generation: None,
        })
    }

    fn active_control_lease(
        &self,
        show: &ShowSnapshot,
        expected: Option<MaterialKind>,
    ) -> Result<&EngineLease, String> {
        let Some(current) = self.current.as_ref() else {
            return Err("локальный движок не открыт".into());
        };
        if current.phase != PlaybackPhase::Active {
            return Err("локальный движок ещё не активен".into());
        }
        if expected.is_some_and(|expected| current.identity.kind != expected) {
            return Err("команда не применима к открытому материалу".into());
        }
        if expected.is_none()
            && !matches!(
                current.identity.kind,
                MaterialKind::PowerPoint | MaterialKind::Pdf | MaterialKind::Image
            )
        {
            return Err("шаг доступен только Native/PDF/Image".into());
        }
        if let Some(active) = show.active() {
            if active.closing
                || active.group_id != current.identity.group_id
                || !active
                    .material
                    .sha256
                    .eq_ignore_ascii_case(&current.identity.file.sha256)
            {
                return Err("команда относится к другому показу".into());
            }
        } else if !current.identity.standalone {
            return Err("самостоятельный движок уже закрыт".into());
        }
        Ok(current)
    }

    fn push_local_control_effect(
        &mut self,
        id: EffectId,
        generation: EngineGeneration,
        kind: &'static str,
        effect: PlatformEffect,
    ) -> Result<(), String> {
        if self.pending_effects.len() >= MAX_PENDING_EFFECTS {
            self.last_error = Some("очередь playback effects заполнена".into());
            return Err("очередь platform effects заполнена".into());
        }
        match self.effects.try_send(effect) {
            Ok(()) => {
                self.pending_effects.insert(
                    id,
                    PendingPlaybackEffect {
                        generation,
                        kind,
                        deadline: Instant::now() + CONTROL_DEADLINE,
                    },
                );
                self.last_effect_status = Some(format!("{kind}: queued"));
                self.last_error = None;
                self.dirty = true;
                Ok(())
            }
            Err(TrySendError::Full(_)) => {
                self.last_error = Some(format!("очередь platform effects заполнена при {kind}"));
                Err("очередь platform effects заполнена".into())
            }
            Err(TrySendError::Disconnected(_)) => {
                self.last_error = Some(format!("канал platform effects закрыт при {kind}"));
                Err("канал platform effects закрыт".into())
            }
        }
    }

    fn suppression_matches(&self, identity: &EngineIdentity) -> bool {
        self.suppression
            .as_ref()
            .is_some_and(|suppressed| suppressed.matches(identity))
    }

    /// Поставить open в pending и сразу назначить поколение. Adapter обязан
    /// подтвердить именно эту identity, а не выбрать поколение сам.
    fn queue_pending(&mut self, mut intent: OpenIntent) {
        if intent.generation.is_none() {
            intent.generation = Some(next_generation());
        }
        self.pending_open = Some(intent);
    }

    fn ensure_open(&mut self, intent: OpenIntent, now: Instant) {
        if let Some(current) = self.current.as_ref() {
            if current.identity.same_content(&intent.identity) {
                // Ошибку открытия не скрываем: повторный запуск выполняется
                // явной ReopenCurrent после освобождения refusing движка.
                if !matches!(
                    current.phase,
                    PlaybackPhase::Failed | PlaybackPhase::Unconfirmed
                ) {
                    self.last_error = None;
                }
                return;
            }
        }
        if self
            .pending_open
            .as_ref()
            .is_some_and(|pending| pending.identity.same_content(&intent.identity))
        {
            // Повторная доставка Close после временной перегрузки канала:
            // pending B уже существует, но A всё ещё открыт.
            if self.current.is_some() && self.closing.is_none() {
                self.request_close("material_change", now);
            }
            return;
        }
        self.queue_pending(intent);
        if self.current.is_none() && self.closing.is_none() {
            self.try_open_pending(now);
        } else if self.closing.is_none() {
            self.request_close("material_change", now);
        }
    }

    fn try_open_pending(&mut self, now: Instant) {
        if self.closing.is_some() || self.current.is_some() {
            return;
        }
        if self.pending_effects.len() >= MAX_PENDING_EFFECTS {
            self.last_error = Some("очередь playback effects заполнена".into());
            self.dirty = true;
            return;
        }
        let Some(intent) = self.pending_open.take() else {
            return;
        };
        // Поколение обычно назначено при постановке в pending; fallback
        // сохраняет монотонность для прямого вызова.
        let generation = intent.generation.unwrap_or_else(next_generation);
        let effect_id = next_effect_id();
        let effect = PlatformEffect::LocalOpen {
            id: effect_id,
            generation: generation.0,
            group_id: intent.identity.group_id,
            material_id: intent.identity.material_id,
            material_sha256: intent.identity.file.sha256.clone(),
            size: intent.identity.file.size,
            name: intent.identity.file.name.clone(),
            kind: intent.identity.kind,
            source: intent.identity.path.clone(),
            total_hint: intent.identity.total_hint,
            standalone: intent.identity.standalone,
            target_slide: intent.target.slide,
            target_click: intent.target.click,
            expires_at: now + OPEN_DEADLINE,
        };
        match self.effects.try_send(effect) {
            Ok(()) => {}
            Err(TrySendError::Full(_)) => {
                // Эффект не доставлен: возвращаем намерение в pending и
                // повторим отправку при освобождении очереди.
                self.pending_open = Some(OpenIntent {
                    identity: intent.identity,
                    target: intent.target,
                    generation: Some(generation),
                });
                self.last_error = Some("очередь platform effects заполнена при open".into());
                self.dirty = true;
                return;
            }
            Err(TrySendError::Disconnected(_)) => {
                self.current = Some(EngineLease {
                    identity: intent.identity,
                    generation,
                    phase: PlaybackPhase::Failed,
                    target: intent.target,
                });
                self.last_error =
                    Some("канал platform effects закрыт: open не исполнен".into());
                self.dirty = true;
                return;
            }
        }
        self.current = Some(EngineLease {
            identity: intent.identity,
            generation,
            phase: PlaybackPhase::Opening,
            target: intent.target,
        });
        self.pending_effects.insert(
            effect_id,
            PendingPlaybackEffect {
                generation,
                kind: "local_open",
                deadline: now + OPEN_DEADLINE,
            },
        );
        self.last_effect_status = Some("local_open: queued".into());
        self.last_error = None;
        self.dirty = true;
    }

    fn cancel_open_effects(&mut self, generation: EngineGeneration) {
        let ids: Vec<EffectId> = self
            .pending_effects
            .iter()
            .filter(|(_, pending)| {
                pending.kind == "local_open" && pending.generation == generation
            })
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            mark_effect_cancelled(&self.cancelled_effects, id);
            self.pending_effects.remove(&id);
        }
    }

    fn request_close(&mut self, reason: &str, now: Instant) {
        let Some(current) = self.current.take() else {
            return;
        };
        // Пока LocalClose не исполнен, открытие этого поколения уже не
        // является актуальным намерением.
        self.cancel_open_effects(current.generation);
        if self
            .closing
            .as_ref()
            .is_some_and(|closing| closing.generation == current.generation)
        {
            return;
        }
        if self.pending_effects.len() >= MAX_PENDING_EFFECTS {
            self.last_error = Some("очередь playback effects заполнена".into());
            self.current = Some(current);
            self.dirty = true;
            return;
        }
        let effect_id = next_effect_id();
        let effect = PlatformEffect::LocalClose {
            id: effect_id,
            generation: current.generation.0,
            group_id: current.identity.group_id,
            material_sha256: current.identity.file.sha256.clone(),
            kind: current.identity.kind,
            reason: reason.to_string(),
            expires_at: now + CLOSE_DEADLINE,
        };
        match self.effects.try_send(effect) {
            Ok(()) => {}
            Err(TrySendError::Full(_)) => {
                self.last_error = Some("очередь platform effects заполнена при close".into());
                self.current = Some(current);
                self.dirty = true;
                return;
            }
            Err(TrySendError::Disconnected(_)) => {
                let mut current = current;
                current.phase = PlaybackPhase::Unconfirmed;
                self.current = Some(current);
                self.last_error =
                    Some("канал platform effects закрыт: close не доставлен".into());
                self.dirty = true;
                return;
            }
        }
        self.closing = Some(ClosingLease {
            identity: current.identity,
            generation: current.generation,
            deadline: now + CLOSE_DEADLINE,
            unconfirmed: false,
        });
        self.pending_effects.insert(
            effect_id,
            PendingPlaybackEffect {
                generation: current.generation,
                kind: "local_close",
                deadline: now + CLOSE_DEADLINE,
            },
        );
        self.last_effect_status = Some("local_close: queued".into());
        self.dirty = true;
    }

    fn expire_effects(&mut self, now: Instant) {
        let expired: Vec<(EffectId, PendingPlaybackEffect)> = self
            .pending_effects
            .iter()
            .filter(|(_, pending)| now >= pending.deadline)
            .map(|(id, pending)| (*id, pending.clone()))
            .collect();
        for (id, pending) in expired {
            self.pending_effects.remove(&id);
            if pending.kind == "local_open" {
                if let Some(current) = self.current.as_mut() {
                    if current.generation == pending.generation {
                        current.phase = PlaybackPhase::Unconfirmed;
                    }
                }
                self.last_error = Some("открытие локального движка не подтверждено".into());
            } else {
                self.last_error = Some("закрытие локального движка не подтверждено".into());
            }
            self.last_effect_status = Some(format!("{}: unconfirmed", pending.kind));
            self.dirty = true;
        }
    }
}
