use std::sync::Arc;

use presentator_application::effects::PlatformEffect;
use presentator_application::playback::PlaybackNavAction;
use presentator_application::runtime::ApplicationHandle;
use presentator_core::material::{DisplayMode, MaterialKind};
use presentator_engine_api::{
    CapabilitySupport, EmbeddedMediaControl, EngineGeneration, EngineKind, PlaybackPosition,
    PlayerAdapter, PlayerCapabilities, PlayerCommand, PlayerEvent, PlayerIdentity, PlayerOpen,
    PlayerRequest, PlayerScope, PlayerSubmission,
};
use presentator_fleet::protocol::{MediaControl, VideoControl};

use super::ooxml::OoxmlHost;
use super::stage::StageSender;

pub struct ControllerPseAdapter {
    host: Arc<OoxmlHost>,
    effect: PlatformEffect,
}

impl PlayerAdapter for ControllerPseAdapter {
    fn capabilities(&self) -> PlayerCapabilities {
        EngineKind::OoxmlPowerPoint.capabilities()
    }

    fn try_submit(&mut self, request: PlayerRequest) -> PlayerSubmission {
        if let Err(error) = request.validate() {
            return error;
        }
        if let Some(error) = check_support(self, &request.command) {
            return error;
        }
        match self.host.apply(&self.effect) {
            Some(Ok(())) => receipt_for(&request.command),
            Some(Err(error)) => PlayerSubmission::Failed(error),
            None => PlayerSubmission::Rejected("OOXML effect identity не принята".into()),
        }
    }

    fn poll_events(&mut self, _events: &mut Vec<PlayerEvent>) {
        self.host.flush();
    }
}

pub struct ControllerStageAdapter {
    stage: StageSender,
    effect: PlatformEffect,
    engine: EngineKind,
}

impl PlayerAdapter for ControllerStageAdapter {
    fn capabilities(&self) -> PlayerCapabilities {
        self.engine.capabilities()
    }

    fn supports(&self, command: &PlayerCommand) -> CapabilitySupport {
        if self.engine == EngineKind::NativePowerPoint
            && matches!(command, PlayerCommand::LastViewed { .. } | PlayerCommand::Hyperlink(_))
        {
            return CapabilitySupport::Unsupported;
        }
        self.capabilities().supports(command)
    }

    fn try_submit(&mut self, request: PlayerRequest) -> PlayerSubmission {
        if let Err(error) = request.validate() {
            return error;
        }
        if let Some(error) = check_support(self, &request.command) {
            return error;
        }
        match self.stage.apply(self.effect.clone()) {
            Ok(()) => receipt_for(&request.command),
            Err(_) => PlayerSubmission::Busy("Windows stage host queue заполнена или закрыта".into()),
        }
    }
}

pub fn submit_pse(
    handle: &Arc<ApplicationHandle>,
    host: Arc<OoxmlHost>,
    effect: &PlatformEffect,
) -> PlayerSubmission {
    let request = match request_for_effect(handle, effect, EngineKind::OoxmlPowerPoint) {
        Ok(request) => request,
        Err(error) => return PlayerSubmission::Rejected(error),
    };
    ControllerPseAdapter {
        host,
        effect: effect.clone(),
    }
    .try_submit(request)
}

pub fn submit_stage(
    handle: &Arc<ApplicationHandle>,
    stage: StageSender,
    effect: &PlatformEffect,
) -> PlayerSubmission {
    let engine = stage_engine(handle, effect);
    let request = match request_for_effect(handle, effect, engine) {
        Ok(request) => request,
        Err(error) => return PlayerSubmission::Rejected(error),
    };
    ControllerStageAdapter {
        stage,
        effect: effect.clone(),
        engine,
    }
    .try_submit(request)
}

pub fn is_player_effect(effect: &PlatformEffect) -> bool {
    matches!(
        effect,
        PlatformEffect::LocalOpen { .. }
            | PlatformEffect::LocalClose { .. }
            | PlatformEffect::LocalStep { .. }
            | PlatformEffect::LocalMediaControl { .. }
            | PlatformEffect::LocalRebind { .. }
            | PlatformEffect::LocalVideoControl { .. }
            | PlatformEffect::VideoControl { .. }
            | PlatformEffect::CloseLocalGroup { .. }
    )
}

fn check_support(
    adapter: &dyn PlayerAdapter,
    command: &PlayerCommand,
) -> Option<PlayerSubmission> {
    match adapter.supports(command) {
        CapabilitySupport::Supported => None,
        CapabilitySupport::Unsupported => Some(PlayerSubmission::Unsupported(format!(
            "операция не поддерживается player adapter: {command:?}"
        ))),
        CapabilitySupport::Unknown => Some(PlayerSubmission::Busy(format!(
            "capability player adapter ещё не подтверждена: {command:?}"
        ))),
    }
}

fn receipt_for(command: &PlayerCommand) -> PlayerSubmission {
    if matches!(command, PlayerCommand::Prepare(_) | PlayerCommand::Open(_)) {
        PlayerSubmission::Accepted
    } else {
        PlayerSubmission::Dispatched
    }
}

fn stage_engine(handle: &Arc<ApplicationHandle>, effect: &PlatformEffect) -> EngineKind {
    stage_engine_with_fallback(effect, handle.snapshot().show.playback.engine)
}

fn stage_engine_with_fallback(effect: &PlatformEffect, fallback: EngineKind) -> EngineKind {
    match effect {
        PlatformEffect::LocalOpen { kind, source, .. } => {
            if *kind == MaterialKind::PowerPoint && ooxml_extension(source) {
                EngineKind::OoxmlPowerPoint
            } else {
                EngineKind::resolve(Some(*kind), DisplayMode::Native)
                    .unwrap_or(EngineKind::None)
            }
        }
        PlatformEffect::LocalClose { kind, .. } | PlatformEffect::LocalStep { kind, .. } => {
            EngineKind::resolve(Some(*kind), DisplayMode::Native)
                .unwrap_or(EngineKind::None)
        }
        PlatformEffect::LocalVideoControl { .. } | PlatformEffect::VideoControl { .. } => {
            EngineKind::Video
        }
        PlatformEffect::CloseLocalGroup { engine, .. } => *engine,
        _ => fallback,
    }
}

fn request_for_effect(
    handle: &Arc<ApplicationHandle>,
    effect: &PlatformEffect,
    engine: EngineKind,
) -> Result<PlayerRequest, String> {
    let snapshot = handle.snapshot();
    let show_id = snapshot
        .show
        .active()
        .and_then(|active| active.participants.values().next())
        .map_or(0, |participant| participant.show_id);
    let (group_id, material_sha256, command) = match effect {
        PlatformEffect::LocalOpen {
            group_id,
            material_sha256,
            kind,
            target_slide,
            target_click,
            total_hint,
            ..
        } => {
            let display_mode = if engine == EngineKind::OoxmlPowerPoint {
                DisplayMode::Pse
            } else {
                DisplayMode::Native
            };
            (
                *group_id,
                material_sha256.clone(),
                PlayerCommand::Open(PlayerOpen {
                    material: *kind,
                    display_mode,
                    target: PlaybackPosition {
                        slide: *target_slide,
                        click: *target_click,
                        click_count: None,
                    },
                    total_slides: *total_hint,
                    suppress_auto_media: target_click.is_some(),
                }),
            )
        }
        PlatformEffect::LocalClose {
            group_id,
            material_sha256,
            ..
        }
        | PlatformEffect::CloseLocalGroup {
            group_id,
            material_sha256,
            ..
        } => (*group_id, material_sha256.clone(), PlayerCommand::Close),
        PlatformEffect::LocalStep {
            group_id,
            material_sha256,
            action,
            trigger,
            ..
        } => {
            let command = match action {
                PlaybackNavAction::Next => PlayerCommand::Next,
                PlaybackNavAction::Previous => PlayerCommand::Previous,
                PlaybackNavAction::GoTo(slide) => PlayerCommand::GoToSlide {
                    slide: *slide,
                    semantic_step: None,
                },
                PlaybackNavAction::GoToLastViewed(slide) => {
                    PlayerCommand::LastViewed { slide: *slide }
                }
                PlaybackNavAction::ActivateTrigger => PlayerCommand::Trigger(
                    trigger
                        .clone()
                        .ok_or_else(|| "trigger identity отсутствует".to_string())?,
                ),
                PlaybackNavAction::MediaControl(_) => {
                    return Err("media action требует LocalMediaControl".into());
                }
            };
            (*group_id, material_sha256.clone(), command)
        }
        PlatformEffect::LocalMediaControl {
            group_id,
            material_sha256,
            media,
            control,
            ..
        } => (
            *group_id,
            material_sha256.clone(),
            PlayerCommand::EmbeddedMedia {
                slide: media.slide_number,
                shape_id: media.shape_id as i32,
                media: Some(media.clone()),
                control: embedded_control(*control),
            },
        ),
        PlatformEffect::LocalRebind {
            from_group_id,
            group_id,
            material_sha256,
            standalone,
            ..
        } => (
            *group_id,
            material_sha256.clone(),
            PlayerCommand::Rebind {
                from_group_id: *from_group_id,
                standalone: *standalone,
            },
        ),
        PlatformEffect::LocalVideoControl {
            group_id,
            material_sha256,
            control,
            ..
        }
        | PlatformEffect::VideoControl {
            group_id,
            material_sha256,
            control,
            ..
        } => (
            *group_id,
            material_sha256.clone(),
            video_command(*control),
        ),
        PlatformEffect::RasterRecheck { .. } | PlatformEffect::SceneMaterialStarted { .. } => {
            return Err("effect не является player operation".into());
        }
    };
    Ok(PlayerRequest {
        identity: PlayerIdentity {
            scope: PlayerScope {
                runtime_instance: handle.instance_id(),
                session_id: 0,
                session_epoch: 0,
                group_id,
            },
            show_id,
            generation: EngineGeneration(effect.generation()),
            player: effect.generation(),
            operation_id: effect.id(),
            material_sha256,
            engine,
        },
        command,
        deadline: Some(effect.expires_at()),
    })
}

fn embedded_control(control: MediaControl) -> EmbeddedMediaControl {
    match control {
        MediaControl::Play => EmbeddedMediaControl::Play,
        MediaControl::Pause => EmbeddedMediaControl::Pause,
        MediaControl::Resume => EmbeddedMediaControl::Resume,
        MediaControl::Stop => EmbeddedMediaControl::Stop,
        MediaControl::Restart => EmbeddedMediaControl::Restart,
        MediaControl::Mute => EmbeddedMediaControl::Mute,
        MediaControl::Unmute => EmbeddedMediaControl::Unmute,
    }
}

fn video_command(control: VideoControl) -> PlayerCommand {
    match control {
        VideoControl::Start => PlayerCommand::Play,
        VideoControl::Pause => PlayerCommand::Pause,
        VideoControl::Resume => PlayerCommand::Resume,
        VideoControl::Stop => PlayerCommand::Stop,
        VideoControl::Restart => PlayerCommand::Restart,
        VideoControl::Seek(seconds) => PlayerCommand::Seek {
            seconds,
            relative: false,
        },
        VideoControl::SetMuted(muted) => PlayerCommand::Mute(muted),
    }
}

fn ooxml_extension(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            matches!(extension.to_ascii_lowercase().as_str(), "pptx" | "ppsx")
        })
}

#[cfg(test)]
mod close_group_tests {
    use super::stage_engine_with_fallback;
    use presentator_application::effects::PlatformEffect;
    use presentator_engine_api::EngineKind;
    use std::time::{Duration, Instant};

    #[test]
    fn close_group_preserves_engine_after_show_snapshot_is_cleared() {
        let effect = PlatformEffect::CloseLocalGroup {
            id: 9,
            generation: 3,
            group_id: 7,
            material_sha256: "a".repeat(64),
            engine: EngineKind::OoxmlPowerPoint,
            expires_at: Instant::now() + Duration::from_secs(1),
        };
        assert_eq!(
            stage_engine_with_fallback(&effect, EngineKind::None),
            EngineKind::OoxmlPowerPoint
        );
    }
}
