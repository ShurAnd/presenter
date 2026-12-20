use super::*;

impl AgentShow {
    pub(crate) fn stop_async(&mut self) -> Option<Receiver<()>> {
        if self.stopping {
            presentator_diagnostics::jlog!("[AgentShow] SHUTDOWN_REQUEST_COALESCED");
            let (tx, rx) = channel();
            drop(tx);
            return Some(rx);
        }
        self.stopping = true;
        let lifecycle = self.players.shutdown();
        if lifecycle.retained > 0 {
            presentator_diagnostics::jlog_critical!(
                "[AgentShow] SHUTDOWN_RETAINED players={} unknown={}",
                lifecycle.retained,
                lifecycle.unknown
            );
        }
        self.reset_goto();
        self.resolving = None;
        if let Some(queued) = self.queued_open.take() {
            self.unpin_file(&queued.file, queued.pinned);
        }
        if let Some((_, file, pinned, _)) = self.pse_preparing.take() {
            self.unpin_file(&file, pinned);
        }
        if self.current.is_some() {
            let (operation_id, show_id) = self
                .current
                .as_ref()
                .map(|current| (current.operation_id, current.show_id))
                .unwrap_or((0, 0));
            self.begin_close(operation_id, show_id);
        } else if self.finishing.is_some() {
            if let Some(finishing) = self.finishing.as_mut() {
                finishing.close_posted = false;
            }
            self.close_finishing();
        }
        if !self.pse.shutdown_preparation(Duration::from_millis(50)) {
            presentator_diagnostics::jlog_critical!(
                "[AgentShow] PSE_PREPARE_SHUTDOWN_UNCONFIRMED worker=running"
            );
        }
        self.stage_visible = false;
        ppt::grab_esc(false);
        ppt::grab_chairman_navigation(false);
        ppt::install_esc_hook(|| {});
        let mut pending = Vec::new();
        if let Some(done) = self.host.stop_async() {
            pending.push(done);
        }
        if let Some(mut pdf) = self.pdf.take() {
            if let Some(done) = pdf.stop_async() {
                pending.push(done);
            }
        }
        if let Some(mut image) = self.image.take() {
            if let Some(done) = image.stop_async() {
                pending.push(done);
            }
        }
        if let Some(mut raster) = self.raster.take() {
            if let Some(done) = raster.stop_async() {
                pending.push(done);
            }
        }
        if let Some(video) = self.video.take() {
            if let Some(done) = video.stop_async() {
                pending.push(done);
            }
        }
        for presentation in [&mut self.current, &mut self.finishing] {
            if let Some(done) = presentation.as_mut().and_then(|presentation| presentation.pdf_release.take()) {
                pending.push(done);
            }
            if let Some(done) = presentation.as_mut().and_then(|presentation| presentation.image_release.take()) {
                pending.push(done);
            }
            if let Some(done) = presentation.as_mut().and_then(|presentation| presentation.raster_release.take()) {
                pending.push(done);
            }
            if let Some(done) = presentation.as_mut().and_then(|presentation| presentation.video_release.take()) {
                pending.push(done);
            }
        }
        let (tx, rx) = channel();
        let supervisor = self.players.clone();
        let spawned = std::thread::Builder::new()
            .name("agent-show-shutdown".into())
            .spawn(move || {
                for done in pending {
                    if done.recv().is_err() {
                        return;
                    }
                }
                if supervisor.shutdown_and_wait(Duration::from_millis(500)) {
                    let _ = tx.send(());
                }
            });
        if let Err(error) = spawned {
            presentator_diagnostics::jlog_critical!(
                "[AgentShow] SHUTDOWN_COORDINATOR_SPAWN_FAILED reason={error}"
            );
        }
        Some(rx)
    }
}
