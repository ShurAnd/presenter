use super::*;

#[allow(clippy::too_many_arguments)]
pub trait AgentPlayerExecution {
    fn begin_open_with_generation(
        &mut self,
        generation: u64,
        operation_id: u64,
        show_id: u64,
        kind: MaterialKind,
        display_mode: DisplayMode,
        file: FileMeta,
        resolve: Receiver<Result<PathBuf, String>>,
        pinned: bool,
    );

    fn begin_raster_open_with_generation(
        &mut self,
        generation: u64,
        operation_id: u64,
        show_id: u64,
        file: FileMeta,
        spec: RasterOpenSpec,
        resolve: Receiver<Result<PathBuf, String>>,
        pinned: bool,
    );

    fn close_inner(&mut self, operation_id: u64, show_id: u64);
    fn go_to_slide_inner(
        &mut self,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        slide: u32,
        agent: &AgentHandle,
    );
    fn go_to_click_inner(
        &mut self,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        slide: u32,
        click: i32,
        absolute: bool,
        agent: &AgentHandle,
    );
    fn native_action_inner(
        &mut self,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        action: crate::fleet::protocol::NativeAction,
        agent: &AgentHandle,
    );
    fn pse_native_action(
        &mut self,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        action: crate::fleet::protocol::NativeAction,
        agent: &AgentHandle,
    );
    fn pse_go_to_inner(
        &mut self,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        slide: u32,
        semantic_step: Option<i32>,
        agent: &AgentHandle,
    );
    fn native_media_control(
        &mut self,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        presentation_sha256: &str,
        slide: u32,
        shape_id: i32,
        control: MediaControl,
        media: Option<MediaIdentity>,
        agent: &AgentHandle,
    );
    fn pse_media_control(
        &mut self,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        presentation_sha256: &str,
        slide: u32,
        shape_id: i32,
        control: MediaControl,
        media: Option<MediaIdentity>,
        agent: &AgentHandle,
    );
    fn video_control_inner(
        &mut self,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        control: crate::fleet::protocol::VideoControl,
        agent: &AgentHandle,
    );
    fn go_to_raster(
        &mut self,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        slide: u32,
        agent: &AgentHandle,
    );
    fn native_analysis_ready(&self) -> bool;
    fn current_slide(&self) -> Option<u32>;
    fn video_position(&self) -> Option<f64>;
}

impl AgentPlayerExecution for AgentShow {
    fn begin_open_with_generation(
        &mut self,
        generation: u64,
        operation_id: u64,
        show_id: u64,
        kind: MaterialKind,
        display_mode: DisplayMode,
        file: FileMeta,
        resolve: Receiver<Result<PathBuf, String>>,
        pinned: bool,
    ) {
        AgentShow::begin_open_with_generation(
            self,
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

    fn begin_raster_open_with_generation(
        &mut self,
        generation: u64,
        operation_id: u64,
        show_id: u64,
        file: FileMeta,
        spec: RasterOpenSpec,
        resolve: Receiver<Result<PathBuf, String>>,
        pinned: bool,
    ) {
        AgentShow::begin_raster_open_with_generation(
            self,
            generation,
            operation_id,
            show_id,
            file,
            spec,
            resolve,
            pinned,
        );
    }

    fn close_inner(&mut self, operation_id: u64, show_id: u64) {
        AgentShow::close_inner(self, operation_id, show_id);
    }

    fn go_to_slide_inner(
        &mut self,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        slide: u32,
        agent: &AgentHandle,
    ) {
        AgentShow::go_to_slide_inner(self, session_id, operation_id, show_id, slide, agent);
    }

    fn go_to_click_inner(
        &mut self,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        slide: u32,
        click: i32,
        absolute: bool,
        agent: &AgentHandle,
    ) {
        AgentShow::go_to_click_inner(
            self,
            session_id,
            operation_id,
            show_id,
            slide,
            click,
            absolute,
            agent,
        );
    }

    fn native_action_inner(
        &mut self,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        action: crate::fleet::protocol::NativeAction,
        agent: &AgentHandle,
    ) {
        AgentShow::native_action_inner(self, session_id, operation_id, show_id, action, agent);
    }

    fn pse_native_action(
        &mut self,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        action: crate::fleet::protocol::NativeAction,
        agent: &AgentHandle,
    ) {
        AgentShow::pse_native_action(self, session_id, operation_id, show_id, action, agent);
    }

    fn pse_go_to_inner(
        &mut self,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        slide: u32,
        semantic_step: Option<i32>,
        agent: &AgentHandle,
    ) {
        AgentShow::pse_go_to_inner(
            self,
            session_id,
            operation_id,
            show_id,
            slide,
            semantic_step,
            agent,
        );
    }

    fn native_media_control(
        &mut self,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        presentation_sha256: &str,
        slide: u32,
        shape_id: i32,
        control: MediaControl,
        media: Option<MediaIdentity>,
        agent: &AgentHandle,
    ) {
        AgentShow::native_media_control(
            self,
            session_id,
            operation_id,
            show_id,
            presentation_sha256,
            slide,
            shape_id,
            control,
            media,
            agent,
        );
    }

    fn pse_media_control(
        &mut self,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        presentation_sha256: &str,
        slide: u32,
        shape_id: i32,
        control: MediaControl,
        media: Option<MediaIdentity>,
        agent: &AgentHandle,
    ) {
        AgentShow::pse_media_control(
            self,
            session_id,
            operation_id,
            show_id,
            presentation_sha256,
            slide,
            shape_id,
            control,
            media,
            agent,
        );
    }

    fn video_control_inner(
        &mut self,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        control: crate::fleet::protocol::VideoControl,
        agent: &AgentHandle,
    ) {
        AgentShow::video_control_inner(self, session_id, operation_id, show_id, control, agent);
    }

    fn go_to_raster(
        &mut self,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        slide: u32,
        agent: &AgentHandle,
    ) {
        AgentShow::go_to_raster(self, session_id, operation_id, show_id, slide, agent);
    }

    fn native_analysis_ready(&self) -> bool {
        self.animation_analysis.is_some()
    }

    fn current_slide(&self) -> Option<u32> {
        self.status.current_slide
    }

    fn video_position(&self) -> Option<f64> {
        self.video.as_ref().and_then(|video| video.status().position)
    }
}
