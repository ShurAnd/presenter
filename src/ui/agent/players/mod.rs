use super::*;
use presentator_engine_api::{
    CapabilitySupport, EmbeddedMediaControl, PlayerAdapter, PlayerCapabilities, PlayerCommand,
    PlayerRequest, PlayerSubmission,
};

pub mod image;
mod execution;
pub use execution::AgentPlayerExecution;
pub mod media;
pub mod native;
pub mod navigation;
pub mod pdf;
pub mod pse;
pub mod raster;
pub mod video;

pub enum AgentOpenContext {
    Material {
        kind: MaterialKind,
        display_mode: DisplayMode,
        file: FileMeta,
        resolve: Receiver<Result<PathBuf, String>>,
        pinned: bool,
    },
    Raster {
        file: FileMeta,
        spec: RasterOpenSpec,
        resolve: Receiver<Result<PathBuf, String>>,
        pinned: bool,
    },
}

pub struct AgentAdapterContext<'a> {
    pub show: &'a mut dyn AgentPlayerExecution,
    pub agent: Option<&'a AgentHandle>,
    pub open: Option<AgentOpenContext>,
}

pub fn submit(
    show: &mut AgentShow,
    request: PlayerRequest,
    open: Option<AgentOpenContext>,
    agent: Option<&AgentHandle>,
) -> PlayerSubmission {
    if let Err(error) = request.validate() {
        return error;
    }
    let engine = request.identity.engine;
    let context = AgentAdapterContext { show, agent, open };
    match engine {
        EngineKind::NativePowerPoint => {
            native::NativeAgentAdapter(context).try_submit(request)
        }
        EngineKind::OoxmlPowerPoint => pse::PseAgentAdapter(context).try_submit(request),
        EngineKind::Pdf => pdf::PdfAgentAdapter(context).try_submit(request),
        EngineKind::Image => image::ImageAgentAdapter(context).try_submit(request),
        EngineKind::Raster => raster::RasterAgentAdapter(context).try_submit(request),
        EngineKind::Video => video::VideoAgentAdapter(context).try_submit(request),
        EngineKind::None | EngineKind::Audio | EngineKind::Html => {
            PlayerSubmission::Unsupported(format!("Agent player adapter отсутствует: {engine:?}"))
        }
    }
}

pub fn open(
    context: &mut AgentAdapterContext<'_>,
    request: PlayerRequest,
) -> PlayerSubmission {
    let Some(open) = context.open.take() else {
        return PlayerSubmission::Rejected("Open не содержит platform context".into());
    };
    let PlayerCommand::Open(spec) = request.command else {
        return PlayerSubmission::Rejected("adapter Open ожидал PlayerCommand::Open".into());
    };
    let generation = request.identity.generation.0;
    let operation_id = request.identity.operation_id;
    let show_id = request.identity.show_id;
    match open {
        AgentOpenContext::Material {
            kind,
            display_mode,
            file,
            resolve,
            pinned,
        } => {
            if kind != spec.material || display_mode != spec.display_mode {
                return PlayerSubmission::Rejected(
                    "Open material/display mode не совпадает с adapter context".into(),
                );
            }
            context.show.begin_open_with_generation(
                generation,
                operation_id,
                show_id,
                kind,
                display_mode,
                file,
                resolve,
                pinned,
            );
        }
        AgentOpenContext::Raster {
            file,
            spec: raster,
            resolve,
            pinned,
        } => {
            context.show.begin_raster_open_with_generation(
                generation,
                operation_id,
                show_id,
                file,
                raster,
                resolve,
                pinned,
            );
        }
    }
    PlayerSubmission::Accepted
}

pub fn close_native_backend(show: &mut AgentShow, kind: MaterialKind, finishing: bool) {
    match (kind, finishing) {
        (MaterialKind::PowerPoint, finishing) => {
            let identity = if finishing { show.finishing.as_ref() } else { show.current.as_ref() }
                .map(|current| (current.com_gen, current.show_id, current.close_operation));
            if let Some((generation, show_id, operation_id)) = identity {
                show.host.close_identified(generation, show_id, operation_id);
            } else {
                show.host.close();
            }
        }
        (MaterialKind::Pdf, false) => show.stop_current_pdf(),
        (MaterialKind::Pdf, true) => show.stop_finishing_pdf(),
        (MaterialKind::Image, false) => show.stop_current_image(),
        (MaterialKind::Image, true) => show.stop_finishing_image(),
        (MaterialKind::Video, false) => show.stop_current_video(),
        (MaterialKind::Video, true) => show.stop_finishing_video(),
        (MaterialKind::Audio, _) => {}
    }
}

pub fn close(
    context: &mut AgentAdapterContext<'_>,
    request: &PlayerRequest,
) -> PlayerSubmission {
    context
        .show
        .close_inner(request.identity.operation_id, request.identity.show_id);
    PlayerSubmission::Dispatched
}

pub fn unsupported(
    capabilities: EngineKind,
    command: &PlayerCommand,
) -> PlayerSubmission {
    PlayerSubmission::Unsupported(format!(
        "операция {command:?} не поддерживается {capabilities:?}"
    ))
}

pub fn check_support(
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

pub fn agent<'a>(context: &AgentAdapterContext<'a>) -> Result<&'a AgentHandle, PlayerSubmission> {
    context.agent.ok_or_else(|| {
        PlayerSubmission::Rejected("player command не содержит Fleet Agent handle".into())
    })
}

#[cfg(test)]
mod tests;
