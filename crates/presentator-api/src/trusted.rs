use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Instant;

use presentator_application::commands::{AppCommand, ShowCommand};
use presentator_application::effects::{
    EffectStatus, PlatformEffect, PlatformEffectResult,
};
use presentator_application::material_runtime::MaterialEffect;
use presentator_application::runtime::ApplicationHandle;
use serde::{Deserialize, Serialize};

use crate::identity::{EffectId, GenerationId, GroupId, JsId};

const MAX_PENDING_RESULTS: usize = 128;
const MAX_RESULTS_PER_EFFECT: usize = 16;

pub use presentator_application::audio::{AudioPort, AudioPortFactory};
pub use presentator_core::{Clock, SecretProtector};
pub use presentator_storage::ports::{
    ConfigFileLockProvider, FileLockProvider, FileSafety,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrustedEffectIdentity {
    pub effect_id: EffectId,
    pub generation: GenerationId,
    pub group_id: GroupId,
    pub material_sha256: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deadline_remaining_ms: Option<JsId>,
}

pub fn effect_identity(effect: &PlatformEffect, now: Instant) -> TrustedEffectIdentity {
    let (group_id, material_sha256) = match effect {
        PlatformEffect::CloseLocalGroup {
            group_id,
            material_sha256,
            ..
        }
        | PlatformEffect::VideoControl {
            group_id,
            material_sha256,
            ..
        }
        | PlatformEffect::SceneMaterialStarted {
            group_id,
            material_sha256,
            ..
        }
        | PlatformEffect::LocalOpen {
            group_id,
            material_sha256,
            ..
        }
        | PlatformEffect::LocalClose {
            group_id,
            material_sha256,
            ..
        }
        | PlatformEffect::LocalStep {
            group_id,
            material_sha256,
            ..
        }
        | PlatformEffect::LocalVideoControl {
            group_id,
            material_sha256,
            ..
        } => (*group_id, material_sha256.clone()),
        PlatformEffect::RasterRecheck {
            group_id,
            material_sha256,
            ..
        } => (*group_id, material_sha256.clone()),
    };
    TrustedEffectIdentity {
        effect_id: EffectId::from_u64(effect.id()),
        generation: GenerationId::from_u64(effect.generation()),
        group_id: GroupId::from_u64(group_id),
        material_sha256,
        kind: effect.kind().to_string(),
        deadline_remaining_ms: Some(JsId::from_u64(
            u64::try_from(
                effect
                    .expires_at()
                    .saturating_duration_since(now)
                    .as_millis(),
            )
            .unwrap_or(u64::MAX),
        )),
    }
}

pub enum TrustedResult {
    Platform(AppCommand),
    Material(AppCommand),
}

#[derive(Default)]
pub struct TrustedExecution {
    pub results: Vec<TrustedResult>,
}

impl TrustedExecution {
    pub fn deferred() -> Self {
        Self::default()
    }

    pub fn with_results(results: Vec<TrustedResult>) -> Self {
        Self { results }
    }
}

/// Вызывается только на назначенном platform thread. Executor владеет своими
/// COM/HWND/media resources; dispatcher не переносит их на async worker.
pub trait PlatformEffectExecutor {
    fn execute(&mut self, effect: PlatformEffect) -> TrustedExecution;
}

/// Preparation/hash workers возвращают identity-aware terminal commands через
/// тот же ApplicationHandle. Обычный frontend этот trait не реализует.
pub trait MaterialEffectExecutor {
    fn execute(&mut self, effect: MaterialEffect) -> TrustedExecution;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EffectPumpReport {
    pub platform_effects: usize,
    pub material_effects: usize,
    pub delivered_results: usize,
    pub pending_results: usize,
}

pub struct TrustedEffectDispatcher {
    handle: Arc<ApplicationHandle>,
    platform: Box<dyn PlatformEffectExecutor>,
    material: Box<dyn MaterialEffectExecutor>,
    pending: VecDeque<TrustedResult>,
}

impl TrustedEffectDispatcher {
    pub fn new(
        handle: Arc<ApplicationHandle>,
        platform: Box<dyn PlatformEffectExecutor>,
        material: Box<dyn MaterialEffectExecutor>,
    ) -> Self {
        Self {
            handle,
            platform,
            material,
            pending: VecDeque::new(),
        }
    }

    /// Неблокирующий шаг назначенного adapter thread. React render/Tauri IPC
    /// не участвуют в scheduling. При busy новые effects не забираются, пока
    /// bounded terminal backlog не будет доставлен.
    pub fn pump(&mut self, limit: usize) -> EffectPumpReport {
        let mut report = EffectPumpReport::default();
        self.flush_pending(&mut report);
        if !self.pending.is_empty() {
            report.pending_results = self.pending.len();
            return report;
        }
        let limit = limit.clamp(1, 32);
        let now = Instant::now();
        for effect in self.handle.drain_platform_effects(limit) {
            report.platform_effects += 1;
            let cancelled = self.handle.take_effect_cancelled(effect.id());
            let expired = now >= effect.expires_at();
            if cancelled || expired {
                self.pending.push_back(TrustedResult::Platform(AppCommand::Show(
                    ShowCommand::EffectResult(PlatformEffectResult {
                        id: effect.id(),
                        generation: effect.generation(),
                        status: EffectStatus::Cancelled,
                        error: Some(if cancelled {
                            "effect cancelled before execution".into()
                        } else {
                            "effect deadline expired before execution".into()
                        }),
                    }),
                )));
            } else {
                let execution = self.platform.execute(effect);
                self.enqueue_execution(execution);
            }
            self.flush_pending(&mut report);
            if !self.pending.is_empty() {
                break;
            }
        }
        if self.pending.is_empty() {
            for effect in self.handle.drain_material_effects(limit) {
                report.material_effects += 1;
                let execution = self.material.execute(effect);
                self.enqueue_execution(execution);
                self.flush_pending(&mut report);
                if !self.pending.is_empty() {
                    break;
                }
            }
        }
        report.pending_results = self.pending.len();
        report
    }

    fn enqueue_execution(&mut self, mut execution: TrustedExecution) {
        if execution.results.len() > MAX_RESULTS_PER_EFFECT {
            presentator_diagnostics::jlog!(
                "[ApplicationApi] adapter_result_contract_violation count={} limit={MAX_PENDING_RESULTS}; results_rejected",
                execution.results.len()
            );
            execution.results.clear();
        }
        self.pending.extend(execution.results);
    }

    fn flush_pending(&mut self, report: &mut EffectPumpReport) {
        loop {
            let Some(result) = self.pending.pop_front() else { break };
            let delivered = match result {
                TrustedResult::Platform(command) => self
                    .handle
                    .try_submit_retain(command)
                    .map(|_| ())
                    .map_err(|(error, command)| {
                        (error, TrustedResult::Platform(command))
                    }),
                TrustedResult::Material(command) => self
                    .handle
                    .try_submit_material_result(command)
                    .map(|_| ())
                    .map_err(|(error, command)| {
                        (error, TrustedResult::Material(command))
                    }),
            };
            match delivered {
                Ok(()) => report.delivered_results += 1,
                Err((_error, result)) => {
                    self.pending.push_front(result);
                    break;
                }
            }
        }
    }
}

/// Ограниченный будущий контракт OOXML player. Он не является UserCommand и
/// не подключён к production в этом пакете. Каждое наблюдение привязано к
/// конкретному player/generation/authority и ожидаемой операции.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OoxmlPlayerObservation {
    pub player_instance: String,
    pub engine_generation: u64,
    pub authority_epoch: u64,
    pub expected_operation: Option<u64>,
    pub position: presentator_application::playback::PlaybackPosition,
    pub phase: presentator_application::playback::PlaybackPhase,
}
