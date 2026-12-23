use super::super::native_stage::{self, NativeStage, NativeStageInput, SceneOverlay};
use crate::engines::image::frame::{AgentBackground, AgentFrame};
use crate::{background, display};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::Arc;
use std::time::{Duration, Instant};

const ENSURE_PAINT_TIMEOUT: Duration = Duration::from_millis(500);
const MONITOR_REFRESH: Duration = Duration::from_millis(500);
const PREPARE_WORKER_SHUTDOWN: Duration = if cfg!(debug_assertions) {
    Duration::from_secs(30)
} else {
    Duration::from_secs(3)
};

#[derive(Clone, Debug, Default)]
pub(crate) struct StageEvidence {
    pub(crate) created: bool,
    pub(crate) positioned: bool,
    pub(crate) background_painted: bool,
    pub(crate) background_visible: bool,
    pub(crate) occluded_by_peer: bool,
    pub(crate) frame_id: u64,
    pub(crate) window_id: isize,
    pub(crate) monitor_rect: Option<(i32, i32, i32, i32)>,
    pub(crate) dpi: Option<u32>,
    pub(crate) background_attempted: bool,
    pub(crate) background_loading: bool,
    pub(crate) background_ready: bool,
    pub(crate) current_frame_painted: bool,
    pub(crate) last_error: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct StagePresentation {
    pub(crate) painted: bool,
    pub(crate) evidence: StageEvidence,
}

struct BackgroundLoader {
    jobs: SyncSender<()>,
    results: Receiver<Result<background::Frames, String>>,
    stop: Arc<AtomicBool>,
    done: Arc<AtomicBool>,
}

impl BackgroundLoader {
    fn spawn() -> Result<Self, String> {
        let (jobs, job_rx) = sync_channel::<()>(1);
        let (results, result_rx) = sync_channel(1);
        let stop = Arc::new(AtomicBool::new(false));
        let done = Arc::new(AtomicBool::new(false));
        let worker_stop = stop.clone();
        let worker_done = done.clone();
        std::thread::Builder::new()
            .name("presentator-stage-background".into())
            .spawn(move || {
                while !worker_stop.load(Ordering::SeqCst) {
                    let Ok(()) = job_rx.recv() else { break };
                    if worker_stop.load(Ordering::SeqCst) {
                        break;
                    }
                    let _ = results.try_send(background::load(8192));
                }
                worker_done.store(true, Ordering::SeqCst);
            })
            .map_err(|error| format!("StageHost background worker: {error}"))?;
        Ok(Self { jobs, results: result_rx, stop, done })
    }

    fn request(&self) -> bool {
        self.jobs.try_send(()).is_ok()
    }

    fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = self.jobs.try_send(());
    }
}

pub(super) struct StageHost {
    native: NativeStage,
    evidence: StageEvidence,
    inputs: VecDeque<NativeStageInput>,
    background: Option<AgentBackground>,
    loader: Option<BackgroundLoader>,
    visible: bool,
    top: bool,
    showing_material: bool,
    overlay: Option<SceneOverlay>,
    monitor: String,
    monitor_rect: Option<(i32, i32, i32, i32)>,
    monitor_refreshed: Instant,
    mock: bool,
    mock_created: bool,
    destroyed: bool,
}

impl StageHost {
    pub(super) fn new() -> Self {
        let mut host = Self {
            native: NativeStage::new(),
            evidence: StageEvidence::default(),
            inputs: VecDeque::new(),
            background: None,
            loader: None,
            visible: false,
            top: true,
            showing_material: false,
            overlay: None,
            monitor: crate::bootstrap::load_main_config().monitor,
            monitor_rect: None,
            monitor_refreshed: Instant::now() - MONITOR_REFRESH,
            mock: cfg!(test),
            mock_created: false,
            destroyed: false,
        };
        if !host.mock {
            if let Err(error) = host.native.ensure() {
                host.evidence.last_error = Some(error);
            }
            host.refresh_monitor(true);
            host.refresh_evidence();
        }
        host
    }

    pub(super) fn evidence(&self) -> StageEvidence {
        self.evidence.clone()
    }

    pub(super) fn take_inputs(&mut self) -> Vec<NativeStageInput> {
        self.inputs.drain(..).collect()
    }

    pub(super) fn reload_background(&mut self) {
        self.evidence.background_attempted = false;
        self.evidence.background_loading = false;
        self.evidence.background_ready = self.background.is_some();
        self.evidence.last_error = None;
    }

    fn ensure_loader(&mut self) {
        if self.background.is_some() || self.evidence.background_attempted || self.destroyed {
            return;
        }
        self.evidence.background_attempted = true;
        self.evidence.background_loading = true;
        if self.mock {
            self.evidence.background_loading = false;
            return;
        }
        if self.loader.is_none() {
            match BackgroundLoader::spawn() {
                Ok(loader) => self.loader = Some(loader),
                Err(error) => {
                    self.evidence.background_loading = false;
                    self.evidence.last_error = Some(error.clone());
                    presentator_diagnostics::jlog_critical!(
                        "[StageHost] BACKGROUND_WORKER_FAILED reason={error}"
                    );
                    return;
                }
            }
        }
        if !self.loader.as_ref().is_some_and(BackgroundLoader::request) {
            self.evidence.background_loading = false;
            self.evidence.last_error = Some("очередь загрузки фона StageHost недоступна".into());
        }
    }

    fn poll_background(&mut self) {
        let Some(loader) = &self.loader else { return };
        match loader.results.try_recv() {
            Ok(Ok(frames)) => {
                self.background = Some(AgentBackground::new(frames));
                self.evidence.background_loading = false;
                self.evidence.background_ready = true;
                self.evidence.last_error = None;
            }
            Ok(Err(error)) => {
                self.evidence.background_loading = false;
                self.evidence.last_error = Some(error.clone());
                presentator_diagnostics::jlog!("[StageHost] BACKGROUND_LOAD_FAILED reason={error}");
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                if !loader.done.load(Ordering::SeqCst) {
                    self.evidence.last_error = Some("загрузчик фона завершился без результата".into());
                }
                self.evidence.background_loading = false;
            }
        }
    }

    fn refresh_monitor(&mut self, force: bool) {
        if !force && self.monitor_refreshed.elapsed() < MONITOR_REFRESH {
            return;
        }
        self.monitor_refreshed = Instant::now();
        self.monitor_rect = display::target_rect(&self.monitor);
        if let Some(rect) = self.monitor_rect {
            let extra_h = if presentator_visual_lab::is_active() { 0 } else { 1 };
            self.native.set_target_rect((rect.0, rect.1, rect.2, rect.3 + extra_h));
        }
    }

    fn positioned(&self) -> bool {
        let Some(expected) = self.monitor_rect else { return false };
        let Some(actual) = self.native.rect() else { return false };
        actual.0 == expected.0
            && actual.1 == expected.1
            && actual.2 - actual.0 == expected.2
            && if presentator_visual_lab::is_active() {
                actual.3 - actual.1 == expected.3
            } else {
                actual.3 - actual.1 >= expected.3
            }
    }

    fn refresh_evidence(&mut self) {
        if self.mock {
            self.evidence.created = self.mock_created && !self.destroyed;
            self.evidence.positioned = self.mock_created && !self.destroyed;
            self.evidence.window_id = if self.mock_created && !self.destroyed { 1 } else { 0 };
            self.evidence.monitor_rect = self.monitor_rect.or(Some((0, 0, 1920, 1080)));
            self.evidence.dpi = Some(96);
            self.evidence.background_painted = self.visible && !self.showing_material && !self.destroyed;
            self.evidence.background_visible = self.evidence.background_painted;
            self.evidence.occluded_by_peer = false;
            self.evidence.current_frame_painted = self.visible && !self.destroyed;
            if self.visible && !self.destroyed {
                self.evidence.frame_id = self.evidence.frame_id.max(1);
            }
            return;
        }
        self.evidence.created = self.native.hwnd() != 0;
        self.evidence.window_id = self.native.hwnd();
        self.evidence.monitor_rect = self.monitor_rect;
        self.evidence.positioned = self.positioned();
        self.evidence.dpi = self.native.dpi();
        self.evidence.current_frame_painted = self.native.requested_painted();
        self.evidence.background_painted = self.visible
            && !self.showing_material
            && self.native.requested_painted();
        self.evidence.background_visible = self.evidence.background_painted
            && self.evidence.positioned
            && self.native.has_visibility_evidence();
        self.evidence.occluded_by_peer = self.evidence.background_painted
            && self.evidence.positioned
            && !self.evidence.background_visible
            && self.native.occluded_by_peer_stage();
        self.evidence.frame_id = if self.native.is_painted() { self.evidence.frame_id.max(1) } else { 0 };
    }

    fn present_internal(
        &mut self,
        frame: Option<&AgentFrame>,
        cover: bool,
        overlay: Option<SceneOverlay>,
        top: bool,
    ) -> Result<bool, String> {
        self.showing_material = frame.is_some();
        self.top = top;
        self.overlay = overlay.clone();
        if self.mock && frame.is_none() {
            self.ensure_loader();
        }
        if self.mock {
            self.evidence.frame_id = self.evidence.frame_id.wrapping_add(1).max(1);
            self.refresh_evidence();
            return Ok(true);
        }
        self.poll_background();
        self.native.ensure()?;
        self.refresh_monitor(true);
        self.native.set_topmost(top);
        let background_frame = if frame.is_none() {
            if let Some(background) = self.background.as_mut() {
                let _ = background.tick();
                Some(background.frame().clone())
            } else {
                None
            }
        } else {
            None
        };
        let selected = frame.or(background_frame.as_ref());
        let painted = self.native.present(selected, if frame.is_some() { cover } else { true }, overlay)?;
        self.native.set_topmost(top);
        if frame.is_none() {
            self.ensure_loader();
        }
        native_stage::take_painted(&mut self.native);
        self.refresh_evidence();
        Ok(painted)
    }

    pub(super) fn ensure_covered(&mut self) -> Result<StageEvidence, String> {
        self.ensure_covered_inner(true)
    }

    pub(super) fn emergency_cover(&mut self) -> Result<StageEvidence, String> {
        self.ensure_covered_inner(false)
    }

    fn ensure_covered_inner(&mut self, sync_compositor: bool) -> Result<StageEvidence, String> {
        self.visible = true;
        self.destroyed = false;
        self.mock_created = true;
        let _ = self.present_internal(None, true, None, true)?;
        if !self.mock {
            #[cfg(windows)]
            if sync_compositor {
                unsafe {
                    windows::Win32::Graphics::Dwm::DwmFlush()
                        .map_err(|error| format!("DwmFlush(StageHost): {error}"))?;
                }
            }
            if !presentator_visual_lab::is_active() {
                self.native.focus();
            }
            let deadline = Instant::now() + ENSURE_PAINT_TIMEOUT;
            loop {
                self.native.poll_prepare(self.overlay.clone())?;
                let inputs = self.native.pump();
                self.inputs.extend(inputs);
                native_stage::take_painted(&mut self.native);
                self.refresh_evidence();
                if self.evidence.background_painted
                    && (self.evidence.background_visible
                        || (crate::storage::profile::is_lab()
                            && !presentator_visual_lab::is_active()
                            && self.evidence.occluded_by_peer))
                {
                    break;
                }
                if Instant::now() >= deadline {
                    break;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        self.refresh_evidence();
        Ok(self.evidence())
    }

    pub(super) fn present(
        &mut self,
        frame: Option<AgentFrame>,
        cover: bool,
        overlay: Option<SceneOverlay>,
        top: bool,
        focus: bool,
    ) -> Result<StagePresentation, String> {
        self.visible = true;
        self.destroyed = false;
        self.mock_created = true;
        let mut painted = self.present_internal(frame.as_ref(), cover, overlay, top)?;
        if focus && !self.mock && !presentator_visual_lab::is_active() {
            self.native.focus();
        }
        let inputs = self.native.pump();
        self.inputs.extend(inputs);
        native_stage::take_painted(&mut self.native);
        painted |= !self.mock && self.native.requested_painted();
        self.refresh_evidence();
        Ok(StagePresentation { painted, evidence: self.evidence() })
    }

    pub(super) fn tick(&mut self) {
        if !self.visible || self.destroyed {
            return;
        }
        self.poll_background();
        if !self.mock {
            self.refresh_monitor(false);
            if !self.showing_material {
                let frame = self.background.as_mut().map(|background| {
                    let _ = background.tick();
                    background.frame().clone()
                });
                if let Some(frame) = frame.as_ref() {
                    let _ = self.native.present(Some(frame), true, self.overlay.clone());
                }
            }
            let inputs = self.native.pump();
            self.inputs.extend(inputs);
            native_stage::take_painted(&mut self.native);
        }
        self.refresh_evidence();
    }

    pub(super) fn hide(&mut self) {
        self.visible = false;
        if !self.mock {
            self.native.hide();
        }
        self.evidence.background_painted = false;
        self.evidence.background_visible = false;
        self.evidence.occluded_by_peer = false;
    }

    pub(super) fn shutdown(&mut self) {
        if let Some(loader) = &self.loader {
            loader.stop();
        }
        self.visible = false;
        if !self.mock {
            self.native.destroy();
        }
        self.destroyed = true;
        self.mock_created = false;
        self.evidence.created = false;
        self.evidence.positioned = false;
        self.evidence.background_painted = false;
        self.evidence.background_visible = false;
        self.evidence.occluded_by_peer = false;
        self.evidence.window_id = 0;
    }

    pub(super) fn workers_done(&self) -> bool {
        self.native.wait_workers(PREPARE_WORKER_SHUTDOWN)
            && self.loader.as_ref().is_none_or(|loader| loader.done.load(Ordering::SeqCst))
    }
}

impl Drop for StageHost {
    fn drop(&mut self) {
        self.shutdown();
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn s24_background_decode_failure_keeps_opaque_fallback() {
        let mut stage = StageHost::new();
        stage.evidence.background_attempted = true;
        stage.evidence.background_loading = false;
        stage.evidence.last_error = Some("injected damaged background".into());
        let evidence = stage.ensure_covered().unwrap();
        assert!(evidence.created && evidence.positioned);
        assert!(evidence.background_painted && evidence.background_visible);
        assert!(!evidence.background_ready);
        assert!(evidence.last_error.is_some());
    }

    #[test]
    fn s25_resize_preserves_window_and_negative_coordinates() {
        let mut stage = StageHost::new();
        let initial = stage.ensure_covered().unwrap();
        stage.monitor_rect = Some((-1920, -100, 0, 980));
        stage.refresh_evidence();
        let resized = stage.ensure_covered().unwrap();
        assert_eq!(resized.monitor_rect, Some((-1920, -100, 0, 980)));
        assert_eq!(resized.window_id, initial.window_id);
        assert!(resized.positioned && resized.background_visible);
    }

    #[test]
    fn s26_monitor_loss_uses_primary_fallback_without_recreating_stage() {
        let mut stage = StageHost::new();
        stage.monitor_rect = Some((1920, 0, 3840, 1080));
        let initial = stage.ensure_covered().unwrap();
        stage.monitor_rect = Some((0, 0, 1920, 1080));
        let fallback = stage.ensure_covered().unwrap();
        assert_eq!(fallback.monitor_rect, Some((0, 0, 1920, 1080)));
        assert_eq!(fallback.window_id, initial.window_id);
        assert!(fallback.positioned && fallback.background_visible);
    }
}
