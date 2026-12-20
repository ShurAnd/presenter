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

use presentator_fleet::protocol::FileMeta;
use presentator_core::material::MaterialKind;
use presentator_engine_api::{
    PlayerEvent, PlayerEventKind, PlayerIdentity, PlayerOperationKind, PlayerPhase,
    PlayerScope, PlayerSlot, PlayerStartDecision,
};

use super::effects::{
    mark_effect_cancelled, next_effect_id, CancelledEffectSet, EffectId, EffectStatus,
    PlatformEffect, PlatformEffectResult,
};
use super::material_snapshot::{MaterialSnapshot, MaterialView};
use super::playback::{
    EngineGeneration, EngineKind, LocalEngineObservation, PlaybackCommand,
    PlaybackLifecycleSnapshot, PlaybackNavAction, PlaybackPhase, PlaybackPosition, VideoObservation,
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

fn controller_engine(identity: &EngineIdentity) -> EngineKind {
    let ooxml = identity.kind == MaterialKind::PowerPoint
        && identity
            .path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| matches!(extension.to_ascii_lowercase().as_str(), "pptx" | "ppsx"));
    EngineKind::resolve(
        Some(identity.kind),
        if ooxml {
            presentator_core::material::DisplayMode::Pse
        } else {
            presentator_core::material::DisplayMode::Native
        },
    )
    .expect("controller engine policy produces a valid material/display combination")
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
    engine: EngineKind,
    target: PlaybackPosition,
    video: Option<VideoObservation>,
}

#[derive(Clone, Debug)]
struct ClosingLease {
    identity: EngineIdentity,
    generation: EngineGeneration,
    engine: EngineKind,
    operation_id: EffectId,
    deadline: Instant,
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

pub struct PlaybackRuntime {
    effects: SyncSender<PlatformEffect>,
    cancelled_effects: CancelledEffectSet,
    players: PlayerSlot,
    runtime_instance: u64,
    current: Option<EngineLease>,
    pending_open: Option<OpenIntent>,
    closing: Option<ClosingLease>,
    standalone: Option<OpenIntent>,
    suppression: Option<OpenSuppression>,
    enabled: bool,
    retired: usize,
    pending_effects: BTreeMap<EffectId, PendingPlaybackEffect>,
    /// Rebind меняет только Fleet identity уже открытого встроенного ресурса.
    /// До terminal Completed текущий lease сохраняет прежнюю group identity.
    pending_rebind: Option<(EffectId, u64)>,
    /// Момент, с которого pending open ожидает доставки adapter'у. Собственный
    /// предел не продлевается каждым tick: иначе переполненный канал держал бы
    /// намерение вечно.
    pending_open_since: Option<Instant>,
    /// Момент, с которого Close не удаётся доставить из-за Full. После
    /// собственного предела runtime перестаёт повторять доставку и честно
    /// сообщает о неизвестном освобождении.
    close_deferred_since: Option<Instant>,
    pdf_target_sent: Option<(EngineGeneration, u32)>,
    last_error: Option<String>,
    last_effect_status: Option<String>,
    dirty: bool,
}

impl PlaybackRuntime {
    pub fn new(
        effects: SyncSender<PlatformEffect>,
        cancelled_effects: CancelledEffectSet,
    ) -> Self {
        Self::new_with_instance(effects, cancelled_effects, 1)
    }

    pub fn new_with_instance(
        effects: SyncSender<PlatformEffect>,
        cancelled_effects: CancelledEffectSet,
        runtime_instance: u64,
    ) -> Self {
        Self {
            effects,
            cancelled_effects,
            players: PlayerSlot::new(),
            runtime_instance,
            current: None,
            pending_open: None,
            closing: None,
            standalone: None,
            suppression: None,
            enabled: true,
            retired: 0,
            pending_effects: BTreeMap::new(),
            pending_rebind: None,
            pending_open_since: None,
            close_deferred_since: None,
            pdf_target_sent: None,
            last_error: None,
            last_effect_status: None,
            dirty: true,
        }
    }

    pub fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    fn player_identity(
        &self,
        identity: &EngineIdentity,
        generation: EngineGeneration,
        operation_id: EffectId,
    ) -> PlayerIdentity {
        let engine = controller_engine(identity);
        PlayerIdentity {
            scope: PlayerScope {
                runtime_instance: self.runtime_instance,
                session_id: 0,
                session_epoch: 0,
                group_id: identity.group_id,
            },
            show_id: identity.group_id,
            generation,
            player: generation.0,
            operation_id,
            material_sha256: identity.file.sha256.to_ascii_lowercase(),
            engine,
        }
    }

    fn apply_player(
        &mut self,
        identity: &EngineIdentity,
        generation: EngineGeneration,
        operation_id: EffectId,
        kind: PlayerEventKind,
    ) {
        let identity = self.player_identity(identity, generation, operation_id);
        self.players.apply(PlayerEvent::new(identity, kind));
        self.dirty = true;
    }

    fn player_phase(&self, generation: EngineGeneration) -> Option<PlaybackPhase> {
        let record = self.players.current().or_else(|| {
            self.players.retired().find(|record| record.identity().generation == generation)
        })?;
        Some(match record.phase() {
            PlayerPhase::Preparing => PlaybackPhase::Preparing,
            PlayerPhase::Opening | PlayerPhase::AwaitingFirstFrame => PlaybackPhase::Opening,
            PlayerPhase::FirstFrame | PlayerPhase::Shown => PlaybackPhase::Active,
            PlayerPhase::Closing => PlaybackPhase::Closing,
            PlayerPhase::Closed => PlaybackPhase::Idle,
            PlayerPhase::Failed if record.operation().unconfirmed => PlaybackPhase::Unconfirmed,
            PlayerPhase::Failed => PlaybackPhase::Failed,
        })
    }

    fn player_unconfirmed(&self, generation: EngineGeneration) -> bool {
        self.players
            .current()
            .filter(|record| record.identity().generation == generation)
            .is_some_and(|record| record.operation().unconfirmed)
    }

    fn player_released(
        &mut self,
        identity: &EngineIdentity,
        generation: EngineGeneration,
        created: bool,
    ) {
        if created {
            self.apply_player(identity, generation, 0, PlayerEventKind::Closed);
            self.apply_player(identity, generation, 0, PlayerEventKind::ResourceReleased);
        } else {
            self.apply_player(identity, generation, 0, PlayerEventKind::ResourceNotCreated);
        }
        self.players.reap();
    }

    pub fn snapshot(&self) -> PlaybackLifecycleSnapshot {
        let (generation, phase, group_id, sha, kind, standalone, position, video, material_id) =
            if let Some(closing) = self.closing.as_ref() {
                (
                    closing.generation,
                    if self.player_unconfirmed(closing.generation) {
                        PlaybackPhase::Unconfirmed
                    } else {
                        PlaybackPhase::Closing
                    },
                    closing.identity.group_id,
                    closing.identity.file.sha256.clone(),
                    Some(closing.identity.kind),
                    closing.identity.standalone,
                    PlaybackPosition::default(),
                    None,
                    closing.identity.material_id,
                )
            } else if let Some(current) = self.current.as_ref() {
                (
                    current.generation,
                    self.player_phase(current.generation).unwrap_or(PlaybackPhase::Failed),
                    current.identity.group_id,
                    current.identity.file.sha256.clone(),
                    Some(current.identity.kind),
                    current.identity.standalone,
                    current.target,
                    current.video,
                    current.identity.material_id,
                )
            } else if let Some(pending) = self.pending_open.as_ref() {
                (
                    EngineGeneration(0),
                    PlaybackPhase::Preparing,
                    pending.identity.group_id,
                    pending.identity.file.sha256.clone(),
                    Some(pending.identity.kind),
                    pending.identity.standalone,
                    pending.target,
                    None,
                    pending.identity.material_id,
                )
            } else {
                (
                    EngineGeneration(0),
                    PlaybackPhase::Idle,
                    0,
                    String::new(),
                    None,
                    false,
                    PlaybackPosition::default(),
                    None,
                    None,
                )
            };
        let engine = self
            .closing
            .as_ref()
            .map(|closing| closing.engine)
            .or_else(|| self.current.as_ref().map(|current| current.engine))
            .unwrap_or_default();
        PlaybackLifecycleSnapshot {
            generation,
            engine,
            material_id,
            enabled: self.enabled,
            phase,
            group_id,
            material_sha256: sha,
            kind,
            standalone,
            position,
            video,
            pending_open: self.pending_open.is_some(),
            pending_generation: self.pending_open.as_ref().and_then(|pending| pending.generation),
            closing: self.closing.is_some(),
            suppressed: self.suppression.is_some(),
            retired: self.retired,
            error: self.last_error.clone(),
            last_effect_status: self.last_effect_status.clone(),
        }
    }

    pub fn local_enabled(&self) -> bool {
        self.enabled
    }

    pub fn step(
        &mut self,
        action: PlaybackNavAction,
        show: &ShowSnapshot,
    ) -> Result<EffectId, String> {
        let id = next_effect_id();
        self.step_with_id(id, action, show)?;
        Ok(id)
    }

    pub fn step_with_id(
        &mut self,
        id: EffectId,
        action: PlaybackNavAction,
        show: &ShowSnapshot,
    ) -> Result<(), String> {
        if matches!(
            action,
            PlaybackNavAction::ActivateTrigger | PlaybackNavAction::MediaControl(_)
        ) {
            return Err("typed action identity отсутствует в LocalStep".into());
        }
        let current = self.active_control_lease(show, None)?;
        let (generation, group_id, material_sha256, kind) = (
            current.generation,
            current.identity.group_id,
            current.identity.file.sha256.clone(),
            current.identity.kind,
        );
        let effect = PlatformEffect::LocalStep {
            id,
            generation: generation.0,
            group_id,
            material_sha256,
            kind,
            action,
            trigger: None,
            expires_at: Instant::now() + CONTROL_DEADLINE,
        };
        self.push_local_control_effect(id, generation, "local_step", effect)
    }

    pub fn trigger_with_id(
        &mut self,
        id: EffectId,
        trigger: presentator_core::interactive::TriggerIdentity,
        show: &ShowSnapshot,
    ) -> Result<(), String> {
        if !trigger.is_valid() {
            return Err("некорректная trigger identity".into());
        }
        let current = self.active_control_lease(show, Some(MaterialKind::PowerPoint))?;
        if !current
            .identity
            .file
            .sha256
            .eq_ignore_ascii_case(&trigger.presentation_sha256)
        {
            return Err("trigger относится к другому материалу".into());
        }
        let effect = PlatformEffect::LocalStep {
            id,
            generation: current.generation.0,
            group_id: current.identity.group_id,
            material_sha256: current.identity.file.sha256.clone(),
            kind: current.identity.kind,
            action: PlaybackNavAction::ActivateTrigger,
            trigger: Some(trigger),
            expires_at: Instant::now() + CONTROL_DEADLINE,
        };
        self.push_local_control_effect(id, current.generation, "local_trigger", effect)
    }

    pub fn media_with_id(
        &mut self,
        id: EffectId,
        media: presentator_core::interactive::MediaIdentity,
        control: presentator_fleet::protocol::MediaControl,
        show: &ShowSnapshot,
    ) -> Result<(), String> {
        if !media.is_valid() {
            return Err("некорректная media identity".into());
        }
        let current = self.active_control_lease(show, Some(MaterialKind::PowerPoint))?;
        if !current
            .identity
            .file
            .sha256
            .eq_ignore_ascii_case(&media.presentation_sha256)
        {
            return Err("media action относится к другому материалу".into());
        }
        let effect = PlatformEffect::LocalMediaControl {
            id,
            generation: current.generation.0,
            group_id: current.identity.group_id,
            material_sha256: current.identity.file.sha256.clone(),
            kind: current.identity.kind,
            media,
            control,
            expires_at: Instant::now() + CONTROL_DEADLINE,
        };
        self.push_local_control_effect(id, current.generation, "local_media_control", effect)
    }

    pub fn command(
        &mut self,
        command: PlaybackCommand,
        show: &ShowSnapshot,
        materials: &MaterialSnapshot,
    ) -> Result<(), String> {
        match command {
            PlaybackCommand::OpenStandalone { item_id } => {
                // Явный StartShow всегда разрешает встроенный проигрыватель.
                // SetEnabled остаётся только для совместимости Legacy.
                self.enabled = true;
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
            PlaybackCommand::Step { action } => self.step(action, show).map(|_| ()),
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
                let now = Instant::now();
                self.suppression = None;
                let standalone = self.standalone.clone();
                self.standalone = None;
                if let Some(active) = show.active() {
                    if !active.closing {
                        if let Some(intent) = self.active_intent(active, materials)? {
                            self.queue_pending(intent, now);
                        }
                    }
                } else if let Some(intent) = standalone {
                    self.standalone = Some(intent.clone());
                    self.queue_pending(intent, now);
                }
                if self.current.is_some() {
                    self.request_close("reopen", now);
                }
                self.try_open_pending(now);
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
                    self.clear_pending_open();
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
                self.clear_pending_open();
                self.request_close(&reason, Instant::now());
                self.retry_unconfirmed_close(&reason, Instant::now());
                self.dirty = true;
                Ok(())
            }
        }
    }

    pub fn tick(
        &mut self,
        now: Instant,
        show: &ShowSnapshot,
        materials: &MaterialSnapshot,
        controller: bool,
    ) {
        self.expire_effects(now);
        self.expire_deferred(now);
        if !controller {
            self.standalone = None;
            self.clear_pending_open();
            self.request_close("agent_mode", now);
            return;
        }
        if !self.enabled {
            if self.current.is_some() && self.closing.is_none() {
                self.clear_pending_open();
                self.request_close("operator_show_disabled", now);
            }
            return;
        }
        let close_timeout = self.closing.as_ref().and_then(|closing| {
            (!self.player_unconfirmed(closing.generation) && now >= closing.deadline).then(|| {
                (closing.identity.clone(), closing.generation, closing.operation_id)
            })
        });
        if let Some((identity, generation, operation_id)) = close_timeout {
            self.apply_player(&identity, generation, operation_id, PlayerEventKind::CloseFailed);
            self.last_error = Some(format!(
                "закрытие локального движка generation={} не подтверждено; ресурс остаётся retired",
                generation.0
            ));
            self.last_effect_status = Some("close: unconfirmed".into());
            self.dirty = true;
        }
        if let Some(active) = show.active() {
            if active.closing {
                self.standalone = None;
                self.clear_pending_open();
                if self.current.is_some() {
                    self.request_close("show_closing", now);
                }
                return;
            }
            match self.active_intent(active, materials) {
                Ok(Some(intent)) => {
                    let preserve_embedded = self.current.as_ref().is_some_and(|current| {
                        current.identity.standalone
                            && !intent.identity.standalone
                            && current.identity.kind == intent.identity.kind
                            && current.identity.file.sha256.eq_ignore_ascii_case(
                                &intent.identity.file.sha256,
                            )
                    });
                    if preserve_embedded {
                        self.standalone = None;
                        if let Err(error) = self.rebind_to_group(intent.identity.group_id) {
                            self.last_error = Some(error);
                        }
                        self.dirty = true;
                        return;
                    }
                    self.standalone = None;
                    if self.suppression_matches(&intent.identity) {
                        if self.current.is_some() && self.closing.is_none() {
                            self.request_close("close_current", now);
                        }
                        return;
                    }
                    self.suppression = None;
                    self.ensure_open(intent, now);
                    self.sync_pdf_target(active);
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
            self.clear_pending_open();
            self.request_close("no_active_show", now);
        }
        self.try_open_pending(now);
    }

    pub fn observe_local_engine(&mut self, observation: &LocalEngineObservation) {
        let generation = observation.generation;
        if let Some(closing) = self.closing.as_ref() {
            if closing.generation == generation {
                let identity = closing.identity.clone();
                match observation.phase {
                    PlaybackPhase::Idle => {
                        self.player_released(&identity, generation, true);
                        self.retired = self.retired.saturating_add(1);
                        self.closing = None;
                        self.close_deferred_since = None;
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
                        self.apply_player(&identity, generation, 0, PlayerEventKind::CloseFailed);
                        self.last_error = Some("локальный движок не подтвердил освобождение".into());
                        self.dirty = true;
                    }
                    _ => {}
                }
                return;
            }
        }
        let Some((identity, current_generation)) = self.current.as_ref().map(|current| {
            (current.identity.clone(), current.generation)
        }) else {
            return;
        };
        if current_generation != generation {
            return;
        }
        if let Some(current) = self.current.as_mut() {
            current.engine = observation.kind;
            if observation.video.is_some() {
                current.video = observation.video;
            }
        }
        match observation.phase {
            PlaybackPhase::Opening => {
                self.apply_player(&identity, generation, 0, PlayerEventKind::CommandAccepted(PlayerOperationKind::Open));
            }
            PlaybackPhase::Active => {
                self.apply_player(&identity, generation, 0, PlayerEventKind::ResourceCreated { surface: None });
                self.apply_player(&identity, generation, 0, PlayerEventKind::Opened);
                self.apply_player(&identity, generation, 0, PlayerEventKind::FirstFrame);
                self.apply_player(&identity, generation, 0, PlayerEventKind::Shown);
                if let Some(current) = self.current.as_mut() {
                    current.target = observation.position.unwrap_or(current.target);
                }
                self.pending_effects.retain(|_, pending| {
                    pending.generation != generation || pending.kind != "local_open"
                });
                self.last_effect_status = Some("local_open: completed".into());
            }
            PlaybackPhase::Closing => {
                self.apply_player(&identity, generation, 0, PlayerEventKind::CloseRequested);
            }
            PlaybackPhase::Idle => {
                self.player_released(&identity, generation, true);
                self.current = None;
                self.pending_effects.retain(|_, pending| {
                    pending.generation != generation || pending.kind != "local_open"
                });
                self.last_effect_status = Some("local_engine: idle".into());
            }
            PlaybackPhase::Failed => {
                self.apply_player(&identity, generation, 0, PlayerEventKind::Failed);
                self.last_error = Some("локальный движок сообщил об ошибке".into());
            }
            PlaybackPhase::Unconfirmed => {
                self.apply_player(&identity, generation, 0, PlayerEventKind::CloseFailed);
                self.last_error = Some("локальный движок сообщил об ошибке".into());
            }
            PlaybackPhase::Preparing => {}
        }
        self.dirty = true;
    }

    pub fn complete_effect(&mut self, result: &PlatformEffectResult) {
        if result.status == EffectStatus::BackgroundVisible {
            return;
        }
        let Some(pending) = self.pending_effects.get(&result.id).cloned() else {
            // Поздний результат уже снятого/отменённого эффекта не меняет
            // текущий lifecycle. Это не ошибка доставки.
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
        if pending.kind == "local_rebind" {
            let target = self
                .pending_rebind
                .take_if(|(id, _)| *id == result.id)
                .map(|(_, group_id)| group_id);
            if result.status == EffectStatus::Completed {
                let player = self.current.as_ref().map(|current| {
                    self.player_identity(&current.identity, current.generation, result.id)
                });
                if let (Some(group_id), Some(current)) = (target, self.current.as_mut()) {
                    if current.generation == pending.generation {
                        current.identity.group_id = group_id;
                        current.identity.standalone = false;
                        if let Some(player) = player {
                            self.players.rebind(&player, PlayerScope {
                                runtime_instance: self.runtime_instance,
                                session_id: 0,
                                session_epoch: 0,
                                group_id,
                            });
                        }
                        self.last_error = None;
                        self.last_effect_status = Some("local_rebind: completed".into());
                    }
                }
            }
        }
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
                match pending.kind {
                    "local_open" if result.status == EffectStatus::Cancelled => {
                        // Adapter подтвердил, что open не исполнялся: ресурс
                        // для этого поколения не создан. Lease снимается, и
                        // отдельный Close для него больше не нужен.
                        if self
                            .current
                            .as_ref()
                            .is_some_and(|current| current.generation == pending.generation)
                        {
                            let identity = self.current.as_ref().unwrap().identity.clone();
                            self.player_released(&identity, pending.generation, false);
                            self.current = None;
                        }
                        self.last_effect_status = Some("local_open: cancelled (not created)".into());
                        self.pending_open_since = None;
                        self.try_open_pending(Instant::now());
                    }
                    "local_open" => {
                        if let Some(identity) = self.current.as_ref().and_then(|current| {
                            (current.generation == pending.generation).then(|| current.identity.clone())
                        }) {
                            self.apply_player(
                                &identity,
                                pending.generation,
                                result.id,
                                if result.status == EffectStatus::Unconfirmed {
                                    PlayerEventKind::Timeout
                                } else {
                                    PlayerEventKind::Failed
                                },
                            );
                        }
                    }
                    "local_close" => {
                        // Освобождение не подтверждено. Не выдаём отправку
                        // Close за освобождение и не открываем B поверх
                        // возможно существующего ресурса.
                        let close_failure = self.closing.as_ref().and_then(|closing| {
                            (closing.generation == pending.generation).then(|| {
                                (closing.identity.clone(), closing.operation_id)
                            })
                        });
                        if let Some((identity, operation_id)) = close_failure {
                            self.apply_player(
                                &identity,
                                pending.generation,
                                operation_id,
                                PlayerEventKind::CloseFailed,
                            );
                        }
                    }
                    _ => {}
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
            EffectStatus::BackgroundVisible => {}
            EffectStatus::Completed => {
                self.last_effect_status = Some(format!("{}: completed", pending.kind));
                if pending.kind == "local_close" {
                    // Adapter гарантировал отсутствие ресурса: он либо не был
                    // создан, либо уже освобождён. Это адресный terminal.
                    if let Some(closing) = self.closing.as_ref() {
                        if closing.generation == pending.generation {
                            let identity = closing.identity.clone();
                            self.player_released(&identity, pending.generation, true);
                            self.retired = self.retired.saturating_add(1);
                            self.closing = None;
                            self.last_error = None;
                            self.last_effect_status = Some("close: confirmed".into());
                            self.close_deferred_since = None;
                            self.try_open_pending(Instant::now());
                        }
                    }
                }
                self.dirty = true;
            }
        }
    }

    pub fn shutdown(&mut self) -> crate::playback::PlaybackShutdownReport {
        let lifecycle = self.players.shutdown();
        let pending_open_cancelled = self.clear_pending_open().is_some();
        self.pending_rebind = None;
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
        // Отправленные, но не подтверждённые операции: Close/Step/Video уже
        // могли дойти до adapter'а. Их результат неизвестен.
        let unknown_sent_operations = self
            .pending_effects
            .values()
            .filter(|pending| pending.kind != "local_open")
            .count();
        let unconfirmed_retired = lifecycle.retained + unknown_sent_operations;
        if had_current || had_closing || unknown_sent_operations > 0 {
            // Adapter освобождает ресурс в своём ShutdownBarrier. Отправка
            // Close не считается подтверждённым освобождением, а lease,
            // снятый runtime'ом, — подтверждённым release.
            self.last_error = Some(
                "playback shutdown: освобождение движка/исполнение операций не подтверждено"
                    .into(),
            );
            self.last_effect_status = Some("shutdown: unconfirmed resources".into());
        }
        let pending_effects_cancelled = self.pending_effects.len();
        for (_, pending) in std::mem::take(&mut self.pending_effects) {
            self.last_effect_status = Some(format!("{}: cancelled (shutdown)", pending.kind));
        }
        self.close_deferred_since = None;
        self.pending_open_since = None;
        self.dirty = true;
        crate::playback::PlaybackShutdownReport {
            pending_open_cancelled,
            active_retired: had_current,
            closing_retired: had_closing,
            pending_effects_cancelled,
            // Только подтверждённые Idle/Completed. Shutdown не увеличивает
            // этот счётчик.
            confirmed_retired: self.retired,
            unconfirmed_retired,
            unknown_sent_operations,
            unconfirmed: unconfirmed_retired > 0,
            last_error: self.last_error.clone(),
        }
    }

    fn rebind_to_group(&mut self, group_id: u64) -> Result<(), String> {
        if self.pending_rebind.is_some() {
            return Ok(());
        }
        let Some(current) = self.current.as_ref() else {
            return Err("встроенный движок не открыт".into());
        };
        if !current.identity.standalone || current.identity.group_id == group_id {
            return Ok(());
        }
        let generation = current.generation;
        let id = next_effect_id();
        let effect = PlatformEffect::LocalRebind {
            id,
            generation: generation.0,
            from_group_id: current.identity.group_id,
            group_id,
            material_sha256: current.identity.file.sha256.clone(),
            standalone: false,
            expires_at: Instant::now() + CONTROL_DEADLINE,
        };
        self.push_local_control_effect(id, generation, "local_rebind", effect)?;
        self.pending_rebind = Some((id, group_id));
        presentator_diagnostics::jlog!(
            "[Playback] EMBEDDED_REBIND generation={} group={group_id}",
            generation.0
        );
        Ok(())
    }

    fn sync_pdf_target(&mut self, active: &ShowSnapshot) {
        let Some(target) = active.playback.desired.slide else { return };
        if active.closing || active.kind != Some(MaterialKind::Pdf) {
            return;
        }
        let Some(current) = self.current.as_ref() else { return };
        if self.player_phase(current.generation) != Some(PlaybackPhase::Active)
            || current.identity.kind != MaterialKind::Pdf
            || current.identity.group_id != active.group_id
            || !current.identity.file.sha256.eq_ignore_ascii_case(&active.material.sha256)
        {
            return;
        }
        let generation = current.generation;
        if current.target.slide == Some(target) {
            if self.pdf_target_sent == Some((generation, target)) {
                self.pdf_target_sent = None;
            }
            return;
        }
        if self.pdf_target_sent == Some((generation, target))
            || self.pending_effects.values().any(|pending| {
                pending.generation == generation && pending.kind == "local_step"
            })
        {
            return;
        }
        match self.step(PlaybackNavAction::GoTo(target), active) {
            Ok(_) => self.pdf_target_sent = Some((generation, target)),
            Err(error) => {
                self.last_error = Some(format!("локальный PDF не достиг целевой страницы: {error}"));
                self.dirty = true;
            }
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
        if self.player_phase(current.generation) != Some(PlaybackPhase::Active) {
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
    fn queue_pending(&mut self, mut intent: OpenIntent, now: Instant) {
        if intent.generation.is_none() {
            intent.generation = Some(next_generation());
        }
        // Новый материал/identity получает собственный срок ожидания; повторная
        // доставка того же намерения deadline не продлевает.
        if self
            .pending_open
            .as_ref()
            .is_none_or(|pending| !pending.identity.same_content(&intent.identity))
        {
            self.pending_open_since = Some(now);
        } else {
            self.pending_open_since.get_or_insert(now);
        }
        self.pending_open = Some(intent);
    }

    fn clear_pending_open(&mut self) -> Option<OpenIntent> {
        self.pending_open_since = None;
        self.pending_open.take()
    }

    fn ensure_open(&mut self, intent: OpenIntent, now: Instant) {
        if let Some(current) = self.current.as_ref() {
            if current.identity.same_content(&intent.identity) {
                // Ошибку открытия не скрываем: повторный запуск выполняется
                // явной ReopenCurrent после освобождения refusing движка.
                if !matches!(
                    self.player_phase(current.generation),
                    Some(PlaybackPhase::Failed | PlaybackPhase::Unconfirmed)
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
        self.queue_pending(intent, now);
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
        let outcome = self.players.start(self.player_identity(
            &intent.identity,
            generation,
            effect_id,
        ));
        if outcome.decision != PlayerStartDecision::Start {
            self.pending_open = Some(OpenIntent {
                identity: intent.identity,
                target: intent.target,
                generation: Some(generation),
            });
            self.last_error = Some(format!(
                "локальный player не принят: {:?}; ресурсы прежнего показа сохранены",
                outcome.decision
            ));
            self.dirty = true;
            return;
        }
        match self.effects.try_send(effect) {
            Ok(()) => {
                self.apply_player(
                    &intent.identity,
                    generation,
                    effect_id,
                    PlayerEventKind::CommandAccepted(PlayerOperationKind::Open),
                );
            }
            Err(TrySendError::Full(_)) => {
                // Эффект не доставлен: возвращаем намерение в pending и
                // повторим отправку при освобождении очереди. Собственный
                // предел ожидания не продлевается этим повтором.
                self.apply_player(&intent.identity, generation, effect_id, PlayerEventKind::Failed);
                self.player_released(&intent.identity, generation, false);
                self.pending_open = Some(OpenIntent {
                    identity: intent.identity,
                    target: intent.target,
                    generation: Some(generation),
                });
                self.pending_open_since.get_or_insert(now);
                self.last_error = Some("очередь platform effects заполнена при open".into());
                self.dirty = true;
                return;
            }
            Err(TrySendError::Disconnected(_)) => {
                self.pending_open_since = None;
                self.apply_player(&intent.identity, generation, effect_id, PlayerEventKind::Failed);
                self.current = Some(EngineLease {
                    engine: controller_engine(&intent.identity),
                    identity: intent.identity,
                    generation,
                    target: intent.target,
                    video: None,
                });
                self.last_error =
                    Some("канал platform effects закрыт: open не исполнен".into());
                self.dirty = true;
                return;
            }
        }
        self.pending_open_since = None;
        self.current = Some(EngineLease {
            engine: controller_engine(&intent.identity),
            identity: intent.identity,
            generation,
            target: intent.target,
            video: None,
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

    fn retry_unconfirmed_close(&mut self, reason: &str, now: Instant) {
        if self.current.is_some() {
            return;
        }
        let Some(closing) = self.closing.as_ref() else {
            return;
        };
        if !self.player_unconfirmed(closing.generation) {
            return;
        }
        if self.pending_effects.len() >= MAX_PENDING_EFFECTS {
            self.last_error = Some("очередь playback effects заполнена при повторном close".into());
            self.dirty = true;
            return;
        }
        let identity = closing.identity.clone();
        let generation = closing.generation;
        let effect_id = next_effect_id();
        let effect = PlatformEffect::LocalClose {
            id: effect_id,
            generation: generation.0,
            group_id: identity.group_id,
            material_sha256: identity.file.sha256.clone(),
            kind: identity.kind,
            reason: format!("retry:{reason}"),
            expires_at: now + CLOSE_DEADLINE,
        };
        match self.effects.try_send(effect) {
            Ok(()) => {
                let player = self.player_identity(&identity, generation, effect_id);
                self.players.close(&player);
                if let Some(closing) = self.closing.as_mut() {
                    closing.deadline = now + CLOSE_DEADLINE;
                    closing.operation_id = effect_id;
                }
                self.pending_effects.insert(
                    effect_id,
                    PendingPlaybackEffect {
                        generation,
                        kind: "local_close",
                        deadline: now + CLOSE_DEADLINE,
                    },
                );
                self.last_effect_status = Some("local_close: retry queued".into());
                self.last_error = None;
            }
            Err(TrySendError::Full(_)) => {
                self.last_error = Some("очередь platform effects заполнена при повторном close".into());
            }
            Err(TrySendError::Disconnected(_)) => {
                self.last_error = Some("канал platform effects закрыт: повторный close не доставлен".into());
            }
        }
        self.dirty = true;
    }

    fn request_close(&mut self, reason: &str, now: Instant) {
        self.pending_rebind = None;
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
            self.close_deferred_since.get_or_insert(now);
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
            Ok(()) => {
                let player = self.player_identity(&current.identity, current.generation, effect_id);
                self.players.close(&player);
            }
            Err(TrySendError::Full(_)) => {
                self.last_error = Some("очередь platform effects заполнена при close".into());
                self.current = Some(current);
                self.close_deferred_since.get_or_insert(now);
                self.dirty = true;
                return;
            }
            Err(TrySendError::Disconnected(_)) => {
                self.apply_player(
                    &current.identity,
                    current.generation,
                    effect_id,
                    PlayerEventKind::Timeout,
                );
                self.current = Some(current);
                self.close_deferred_since = None;
                self.last_error =
                    Some("канал platform effects закрыт: close не доставлен".into());
                self.dirty = true;
                return;
            }
        }
        self.close_deferred_since = None;
        self.closing = Some(ClosingLease {
            engine: current.engine,
            identity: current.identity,
            generation: current.generation,
            operation_id: effect_id,
            deadline: now + CLOSE_DEADLINE,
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

    /// Собственные пределы для ещё не доставленных Open/Close. Повторная
    /// отправка на каждом tick не продлевает эти сроки.
    fn expire_deferred(&mut self, now: Instant) {
        if let Some(since) = self.pending_open_since {
            if self.pending_open.is_some()
                && now.saturating_duration_since(since) >= OPEN_DEADLINE
            {
                self.clear_pending_open();
                self.standalone = None;
                self.last_error = Some(
                    "ожидающее открытие локального движка не доставлено adapter'у за 120 с; \
                     намерение отменено"
                        .into(),
                );
                self.last_effect_status = Some("local_open: not delivered".into());
                self.dirty = true;
            }
        }
        if let Some(since) = self.close_deferred_since {
            if now.saturating_duration_since(since) >= CLOSE_DEADLINE {
                self.close_deferred_since = None;
                let close_failure = self.current.as_ref().map(|current| {
                    (current.identity.clone(), current.generation)
                });
                if let Some((identity, generation)) = close_failure {
                    self.apply_player(&identity, generation, 0, PlayerEventKind::Timeout);
                }
                // Не держим pending B вечно: его ожидание относилось к Close,
                // который так и не был доставлен.
                self.clear_pending_open();
                self.last_error = Some(
                    "закрытие локального движка не доставлено adapter'у за 45 с; \
                     освобождение не подтверждено"
                        .into(),
                );
                self.last_effect_status = Some("local_close: not delivered".into());
                self.dirty = true;
            }
        }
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
            match pending.kind {
                "local_open" => {
                    let open_timeout = self.current.as_ref().and_then(|current| {
                        (current.generation == pending.generation).then(|| current.identity.clone())
                    });
                    if let Some(identity) = open_timeout {
                        self.apply_player(&identity, pending.generation, id, PlayerEventKind::Timeout);
                    }
                    self.last_error = Some("открытие локального движка не подтверждено".into());
                }
                "local_close" => {
                    let close_timeout = self.closing.as_ref().and_then(|closing| {
                        (closing.generation == pending.generation).then(|| {
                            (closing.identity.clone(), closing.operation_id)
                        })
                    });
                    if let Some((identity, operation_id)) = close_timeout {
                        self.apply_player(&identity, pending.generation, operation_id, PlayerEventKind::Timeout);
                    }
                    self.last_error =
                        Some("закрытие локального движка не подтверждено".into());
                }
                "local_step" | "local_native_action" => {
                    // Это не закрытие движка: локальный шаг остался без
                    // terminal-подтверждения adapter'а.
                    self.last_error = Some(
                        "локальный шаг не подтверждён adapter'ом за отведённое время".into(),
                    );
                }
                "local_video_control" => {
                    self.last_error = Some(
                        "локальная видеокоманда не подтверждена adapter'ом за отведённое время"
                            .into(),
                    );
                }
                _ => {
                    self.last_error = Some(format!(
                        "{}: terminal result не получен за отведённое время",
                        pending.kind
                    ));
                }
            }
            self.last_effect_status = Some(format!("{}: unconfirmed", pending.kind));
            self.dirty = true;
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    fn identity(sha: &str, group_id: u64) -> EngineIdentity {
        EngineIdentity {
            group_id,
            material_id: Some(7),
            file: FileMeta {
                sha256: sha.into(),
                size: 1,
                name: "probe.pdf".into(),
            },
            kind: MaterialKind::Pdf,
            path: PathBuf::from("probe.pdf"),
            total_hint: Some(1),
            standalone: false,
        }
    }

    #[test]
    fn explicit_close_retries_only_unconfirmed_identity_and_releases_pending_open() {
        let (effects, rx) = std::sync::mpsc::sync_channel(4);
        let mut runtime = PlaybackRuntime::new(effects, crate::effects::new_cancelled_effect_set());
        let now = Instant::now();
        runtime.closing = Some(ClosingLease {
            identity: identity("a", 11),
            generation: EngineGeneration(21),
            engine: EngineKind::Pdf,
            operation_id: 41,
            deadline: now,
        });
        let player = runtime.player_identity(&identity("a", 11), EngineGeneration(21), 41);
        runtime.players.start(player.clone());
        runtime.players.apply(PlayerEvent::new(player.clone(), PlayerEventKind::ResourceCreated { surface: None }));
        runtime.players.close(&player);
        let show = ShowSnapshot::default();
        let materials = MaterialSnapshot::default();
        runtime.command(PlaybackCommand::CloseCurrent { reason: "repeat".into() }, &show, &materials)
            .unwrap();
        assert!(rx.try_recv().is_err(), "ordinary Closing duplicated");

        runtime.apply_player(&identity("a", 11), EngineGeneration(21), 41, PlayerEventKind::CloseFailed);
        runtime.command(PlaybackCommand::CloseCurrent { reason: "retry".into() }, &show, &materials)
            .unwrap();
        let first = match rx.recv().unwrap() {
            PlatformEffect::LocalClose { id, generation, group_id, material_sha256, .. } => {
                assert_eq!((generation, group_id, material_sha256.as_str()), (21, 11, "a"));
                id
            }
            _ => panic!("expected retried LocalClose"),
        };
        assert!(!runtime.player_unconfirmed(EngineGeneration(21)));
        runtime.complete_effect(&PlatformEffectResult {
            id: first,
            generation: 21,
            status: EffectStatus::Unconfirmed,
            error: Some("probe".into()),
        });
        assert!(runtime.player_unconfirmed(EngineGeneration(21)));

        runtime.command(PlaybackCommand::CloseCurrent { reason: "retry-again".into() }, &show, &materials)
            .unwrap();
        let second = match rx.recv().unwrap() {
            PlatformEffect::LocalClose { id, generation, .. } => {
                assert_eq!(generation, 21);
                id
            }
            _ => panic!("expected second LocalClose"),
        };
        assert_ne!(first, second);
        runtime.pending_open = Some(OpenIntent {
            identity: identity("b", 12),
            target: PlaybackPosition::default(),
            generation: Some(EngineGeneration(22)),
        });
        runtime.complete_effect(&PlatformEffectResult {
            id: second,
            generation: 21,
            status: EffectStatus::Completed,
            error: None,
        });
        assert!(runtime.closing.is_none());
        assert!(matches!(rx.recv().unwrap(), PlatformEffect::LocalOpen { generation: 22, material_sha256, .. } if material_sha256 == "b"));
    }

    #[test]
    fn pdf_opening_target_is_recovered_once_per_target_without_stale_replay() {
        let (effects, rx) = std::sync::mpsc::sync_channel(4);
        let mut runtime = PlaybackRuntime::new(effects, crate::effects::new_cancelled_effect_set());
        let identity = identity("pdf-a", 11);
        runtime.current = Some(EngineLease {
            identity: identity.clone(),
            generation: EngineGeneration(21),
            engine: EngineKind::Pdf,
            target: PlaybackPosition { slide: Some(1), click: None, click_count: None },
            video: None,
        });
        runtime.players.start(runtime.player_identity(&identity, EngineGeneration(21), 21));
        let mut show = ShowSnapshot::default();
        show.group_id = 11;
        show.kind = Some(MaterialKind::Pdf);
        show.material = identity.file;
        show.target_slide = presentator_core::material::ShowPosition::Indexed(2);
        show.playback.desired = PlaybackPosition { slide: Some(2), click: None, click_count: None };
        runtime.sync_pdf_target(&show);
        assert!(rx.try_recv().is_err());

        runtime.observe_local_engine(&LocalEngineObservation {
            group_id: 11,
            material_sha256: "pdf-a".into(),
            generation: EngineGeneration(21),
            kind: EngineKind::Pdf,
            phase: PlaybackPhase::Active,
            position: Some(PlaybackPosition { slide: Some(1), click: None, click_count: None }),
            video: None,
            authority_epoch: 0,
        });
        runtime.sync_pdf_target(&show);
        let first = match rx.recv().unwrap() {
            PlatformEffect::LocalStep { id, generation, action: PlaybackNavAction::GoTo(2), .. } => {
                assert_eq!(generation, 21);
                id
            }
            _ => panic!("expected absolute PDF target after Opening"),
        };
        runtime.complete_effect(&PlatformEffectResult {
            id: first,
            generation: 21,
            status: EffectStatus::Cancelled,
            error: Some("probe".into()),
        });
        runtime.sync_pdf_target(&show);
        assert!(rx.try_recv().is_err(), "failed deferred target retried indefinitely");

        show.target_slide = presentator_core::material::ShowPosition::Indexed(3);
        show.playback.desired.slide = Some(3);
        runtime.sync_pdf_target(&show);
        match rx.recv().unwrap() {
            PlatformEffect::LocalStep { generation, action: PlaybackNavAction::GoTo(3), .. } => {
                assert_eq!(generation, 21);
            }
            _ => panic!("new explicit PDF target was lost"),
        }
        runtime.observe_local_engine(&LocalEngineObservation {
            group_id: 11,
            material_sha256: "pdf-a".into(),
            generation: EngineGeneration(21),
            kind: EngineKind::Pdf,
            phase: PlaybackPhase::Active,
            position: Some(PlaybackPosition { slide: Some(3), click: None, click_count: None }),
            video: None,
            authority_epoch: 0,
        });
        runtime.sync_pdf_target(&show);
        assert_eq!(runtime.current.as_ref().unwrap().target.slide, Some(3));
        assert!(runtime.pdf_target_sent.is_none());
    }
}


#[cfg(test)]
mod close_backpressure_tests {
    use super::*;
    use crate::material_snapshot::{MaterialSnapshot, MaterialView, PreparationStatus, TransferStatus};

    #[test]
    fn full_close_deadline_is_unconfirmed() {
        let dir = std::env::temp_dir().join("presentator-close-backpressure.bin");
        std::fs::write(&dir, b"playback").unwrap();
        let material = MaterialView {
            id: 1,
            revision: 1,
            name: "playback-backpressure.bin".into(),
            kind: MaterialKind::Image,
            src: dir,
            pdf: None,
            pages: 1,
            status: PreparationStatus::Ready,
            slides: None,
            repeat: false,
            linked: Vec::new(),
            sha256: Some("f".repeat(64)),
            size: Some(8),
            hash_generation: 1,
            native_ready: true,
            raster_ready: false,
            raster_slides: 0,
            transfer: TransferStatus::Missing,
            transfer_progress: 0,
            transfer_error: None,
            agents: Default::default(),
            readiness_generation: 0,
        };
        let materials = MaterialSnapshot {
            revision: 1,
            materials: std::sync::Arc::new(vec![material]),
            active_material: None,
        };
        let show = ShowSnapshot::default();
        let dummy = |id: u64| PlatformEffect::SceneMaterialStarted {
            id,
            generation: 0,
            group_id: 0,
            material_sha256: String::new(),
            expires_at: Instant::now() + Duration::from_secs(600),
        };
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let mut runtime = PlaybackRuntime::new(tx.clone(), crate::effects::new_cancelled_effect_set());
        runtime.command(PlaybackCommand::OpenStandalone { item_id: 1 }, &show, &materials).unwrap();
        println!("after open: {:?} current={} players={:?}", runtime.snapshot(), runtime.current.is_some(), runtime.players.current().map(|player| (player.phase(), player.resource())));
        let _ = rx.recv();
        tx.send(dummy(2)).unwrap();
        runtime.command(PlaybackCommand::CloseCurrent { reason: "probe_full_close".into() }, &show, &materials).unwrap();
        println!("after close: {:?} current={} players={:?}", runtime.snapshot(), runtime.current.is_some(), runtime.players.current().map(|player| (player.phase(), player.resource())));
        runtime.tick(Instant::now() + Duration::from_secs(46), &show, &materials, true);
        println!("after tick: {:?} current={} players={:?}", runtime.snapshot(), runtime.current.is_some(), runtime.players.current().map(|player| (player.phase(), player.resource())));
        let lifecycle = runtime.snapshot();
        assert_eq!(lifecycle.phase, PlaybackPhase::Unconfirmed);
        assert!(!lifecycle.pending_open);
    }
}
