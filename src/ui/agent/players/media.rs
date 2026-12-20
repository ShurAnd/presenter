use super::*;

impl AgentShow {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn pse_media_control(
        &mut self,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        presentation_sha256: &str,
        slide_number: u32,
        shape_id: i32,
        control: MediaControl,
        media_identity: Option<MediaIdentity>,
        agent: &AgentHandle,
    ) {
        jlog!(
            "[AgentShow] MEDIA_AGENT_RECEIVED session={session_id} operation={operation_id} show={show_id} slide={slide_number} shape={shape_id} control={control:?} display=pse"
        );
        let Some(current) = self.current.as_ref() else {
            reject_media(agent, session_id, operation_id, show_id, "медиа не открыто");
            return;
        };
        let valid = current.kind == MaterialKind::PowerPoint
            && current.display_mode == DisplayMode::Pse
            && current.show_id == show_id
            && !current.closing
            && current.file.sha256.eq_ignore_ascii_case(presentation_sha256)
            && self.status.current_slide == Some(slide_number);
        let Some(identity) = media_identity.filter(|identity| {
            identity.is_valid()
                && identity.slide_number == slide_number
                && u32::try_from(shape_id).ok() == Some(identity.shape_id)
                && identity.presentation_sha256.eq_ignore_ascii_case(&current.file.sha256)
        }) else {
            reject_media(
                agent,
                session_id,
                operation_id,
                show_id,
                "PSE media identity отсутствует или не совпадает",
            );
            return;
        };
        if !valid {
            reject_media(
                agent,
                session_id,
                operation_id,
                show_id,
                "PSE media command имеет устаревшую identity",
            );
            return;
        }
        match self.pse.media(operation_id, show_id, identity, control) {
            Ok(()) => {
                jlog!(
                    "[AgentShow] MEDIA_AGENT_ACCEPTED operation={operation_id} show={show_id} slide={slide_number} shape={shape_id} control={control:?} backend=pse result=accepted"
                );
            }
            Err(error) => reject_media(agent, session_id, operation_id, show_id, error),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn native_media_control(
        &mut self,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        presentation_sha256: &str,
        slide_number: u32,
        shape_id: i32,
        control: MediaControl,
        media_identity: Option<MediaIdentity>,
        agent: &AgentHandle,
    ) {
        jlog!(
            "[AgentShow] MEDIA_AGENT_RECEIVED session={session_id} operation={operation_id} show={show_id} slide={slide_number} shape={shape_id} control={control:?} display={:?}",
            self.current.as_ref().map(|current| current.display_mode),
        );
        let Some(current) = self.current.as_ref() else {
            reject_media(
                agent,
                session_id,
                operation_id,
                show_id,
                "медиа не открыто",
            );
            return;
        };
        if current.kind != MaterialKind::PowerPoint
            || current.display_mode != DisplayMode::Native
            || current.show_id != show_id
            || current.closing
        {
            reject_media(
                agent,
                session_id,
                operation_id,
                show_id,
                "команда не относится к текущему Native PowerPoint",
            );
            return;
        }
        if !current
            .file
            .sha256
            .eq_ignore_ascii_case(presentation_sha256)
        {
            reject_media(
                agent,
                session_id,
                operation_id,
                show_id,
                "команда относится к другому материалу",
            );
            return;
        }
        if self.status.current_slide != Some(slide_number) {
            reject_media(
                agent,
                session_id,
                operation_id,
                show_id,
                "слайд медиа уже изменился",
            );
            return;
        }
        if let Some(identity) = media_identity.as_ref() {
            let identity_matches = identity.is_valid()
                && identity.slide_number == slide_number
                && u32::try_from(shape_id).ok() == Some(identity.shape_id)
                && identity.presentation_sha256.eq_ignore_ascii_case(&current.file.sha256);
            let locally_resolved = self.animation_analysis_sha.as_deref().is_some_and(|sha| {
                sha.eq_ignore_ascii_case(&current.file.sha256)
            }) && self.animation_analysis.as_ref().is_some_and(|analysis| {
                resolve_native_media(analysis, &current.file.sha256, identity).is_some()
            });
            if !identity_matches || !locally_resolved {
                let candidates = self.animation_analysis.as_ref().map(|analysis| {
                    analysis
                        .embedded_media
                        .iter()
                        .map(|candidate| candidate.id.clone())
                        .collect::<Vec<_>>()
                });
                jlog!(
                    "[AgentShow] MEDIA_IDENTITY_REJECT operation={operation_id} identity_matches={identity_matches} locally_resolved={locally_resolved} analysis_sha={:?} identity={identity:?} candidates={candidates:?}",
                    self.animation_analysis_sha
                );
                reject_media(
                    agent,
                    session_id,
                    operation_id,
                    show_id,
                    "media identity не подтверждена локальным PPTX analysis Agent",
                );
                return;
            }
        }
        if operation_id == 0 || operation_id <= self.media_last_operation {
            jlog!(
                "[AgentShow] MEDIA_STALE operation={operation_id} last={} show={show_id}",
                self.media_last_operation
            );
            jlog!(
                "[AgentShow] MEDIA_AGENT_ACCEPTED operation={operation_id} show={show_id} accepted=false reason=stale_operation"
            );
            return;
        }
        let Some(media) = self.media.as_ref() else {
            reject_media(
                agent,
                session_id,
                operation_id,
                show_id,
                "список медиа текущего слайда не подтверждён",
            );
            return;
        };
        if !media.iter().any(|item| item.id == shape_id) {
            reject_media(
                agent,
                session_id,
                operation_id,
                show_id,
                "медиаобъект отсутствует на текущем слайде",
            );
            return;
        }
        self.media_last_operation = operation_id;
        match self.host.media_checked(
            current.com_gen,
            operation_id,
            slide_number as usize,
            shape_id,
            control,
            media_identity,
        ) {
            Ok(()) => {
                self.status.operation_id = operation_id;
                self.status.show_id = show_id;
                self.status.error = None;
                self.dirty = true;
                jlog!(
                    "[AgentShow] MEDIA_ACCEPTED operation={operation_id} show={show_id} slide={slide_number} shape={shape_id} control={control:?}"
                );
                jlog!(
                    "[AgentShow] MEDIA_AGENT_ACCEPTED operation={operation_id} show={show_id} slide={slide_number} shape={shape_id} control={control:?} backend=native result=accepted"
                );
            }
            Err(error) => reject_media(agent, session_id, operation_id, show_id, error),
        }
    }
}

fn reject_media(
    agent: &AgentHandle,
    session_id: u64,
    operation_id: u64,
    show_id: u64,
    reason: impl Into<String>,
) {
    let reason = reason.into();
    jlog!(
        "[AgentShow] MEDIA_AGENT_ACCEPTED operation={operation_id} show={show_id} session={session_id} accepted=false reason={reason}"
    );
    agent.reject_presentation(session_id, operation_id, show_id, reason);
}
