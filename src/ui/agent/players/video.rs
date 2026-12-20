use super::*;
use crate::fleet::protocol::VideoControl;

pub struct VideoAgentAdapter<'a>(pub AgentAdapterContext<'a>);

impl PlayerAdapter for VideoAgentAdapter<'_> {
    fn capabilities(&self) -> PlayerCapabilities {
        EngineKind::Video.capabilities()
    }

    fn try_submit(&mut self, request: PlayerRequest) -> PlayerSubmission {
        if let Some(error) = check_support(self, &request.command) {
            return error;
        }
        let control = match &request.command {
            PlayerCommand::Open(_) => return open(&mut self.0, request),
            PlayerCommand::Close => return close(&mut self.0, &request),
            PlayerCommand::Play => VideoControl::Start,
            PlayerCommand::Pause => VideoControl::Pause,
            PlayerCommand::Resume => VideoControl::Resume,
            PlayerCommand::Stop => VideoControl::Stop,
            PlayerCommand::Restart => VideoControl::Restart,
            PlayerCommand::Mute(muted) => VideoControl::SetMuted(*muted),
            PlayerCommand::Seek { seconds, relative } => {
                let position = if *relative {
                    let Some(current) = self
                        .0
                        .show
                        .video
                        .as_ref()
                        .and_then(|video| video.status().position)
                    else {
                        return PlayerSubmission::Unconfirmed(
                            "относительный Seek не имеет подтверждённой позиции".into(),
                        );
                    };
                    current + seconds
                } else {
                    *seconds
                };
                VideoControl::Seek(position)
            }
            _ => return unsupported(EngineKind::Video, &request.command),
        };
        let agent = match agent(&self.0) {
            Ok(agent) => agent,
            Err(error) => return error,
        };
        self.0.show.video_control_inner(
            request.identity.scope.session_id,
            request.identity.operation_id,
            request.identity.show_id,
            control,
            agent,
        );
        PlayerSubmission::Dispatched
    }
}


impl AgentShow {
    pub(super) fn video_control_inner(
        &mut self,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        control: crate::fleet::protocol::VideoControl,
        agent: &AgentHandle,
    ) {
        let Some(current) = self.current.as_ref() else {
            agent.reject_presentation(session_id, operation_id, show_id, "видео не открыто".into());
            return;
        };
        if current.kind != MaterialKind::Video || current.show_id != show_id || current.closing {
            agent.reject_presentation(session_id, operation_id, show_id, "команда не относится к текущему видео".into());
            return;
        }
        if operation_id == 0 {
            agent.reject_presentation(session_id, operation_id, show_id, "нулевой идентификатор операции".into());
            return;
        }
        // Монотонная история операций видео: повтор и любая более старая команда
        // не должны менять уже более новое намерение. Хранится только последний
        // номер — этого достаточно для строго возрастающих operation_id.
        if operation_id <= current.video_last_operation {
            jlog!(
                "[AgentShow] VIDEO_STALE_COMMAND operation={operation_id} last={} show={show_id}",
                current.video_last_operation
            );
            return;
        }
        let is_mute = matches!(control, crate::fleet::protocol::VideoControl::SetMuted(_));
        // Более новая команда отменяет не применённое раннее намерение того же
        // вида. Mute и Start/Seek хранятся раздельно и не вытесняют друг друга.
        if is_mute {
            if self
                .pending_video_mute
                .as_ref()
                .is_some_and(|pending| pending.operation_id < operation_id)
            {
                self.pending_video_mute = None;
            }
        } else if self
            .pending_video_command
            .as_ref()
            .is_some_and(|pending| pending.operation_id < operation_id)
        {
            self.pending_video_command = None;
        }
        let runtime_state = self.video.as_ref().map(|video| video.status().state);
        let unavailable = runtime_state.is_some_and(|state| {
            matches!(
                state,
                agent_video::VideoRuntimeState::Closing
                    | agent_video::VideoRuntimeState::Closed
                    | agent_video::VideoRuntimeState::Failed
            )
        });
        if unavailable {
            agent.reject_presentation(
                session_id,
                operation_id,
                show_id,
                "VideoRuntime уже закрывается или завершился ошибкой".into(),
            );
            return;
        }
        // Команда может прийти сразу после Open, пока VideoRuntime ещё
        // создаётся/готовится. Не терять номер операции и не выполнять команду
        // вслепую: сохраняется одно последнее ограниченное намерение.
        if runtime_state.is_none() || runtime_state == Some(agent_video::VideoRuntimeState::Preparing) {
            self.current.as_mut().expect("current checked").video_last_operation = operation_id;
            let pending = PendingVideoCommand {
                operation_id,
                show_id,
                control,
                deadline: Instant::now() + VIDEO_COMMAND_WAIT,
            };
            if is_mute {
                self.pending_video_mute = Some(pending);
            } else {
                self.pending_video_command = Some(pending);
            }
            self.status.operation_id = operation_id;
            self.status.show_id = show_id;
            self.status.error = None;
            self.dirty = true;
            jlog!(
                "[AgentShow] VIDEO_COMMAND_PENDING operation={operation_id} show={show_id} control={control:?} state={runtime_state:?} independent_mute={is_mute}"
            );
            return;
        }
        self.current.as_mut().expect("current checked").video_last_operation = operation_id;
        let command = Self::map_video_command(control, operation_id);
        match self.video_command(command) {
            Ok(()) => {
                if let Some(current) = self.current.as_mut() {
                    current.video_applied_operation = operation_id;
                    if matches!(control, crate::fleet::protocol::VideoControl::Seek(_)) {
                        current.video_seek_operation = operation_id;
                    }
                }
                let seek_operation_id = self
                    .current
                    .as_ref()
                    .map_or(0, |current| current.video_seek_operation);
                self.status.operation_id = operation_id;
                self.status.show_id = show_id;
                self.status.error = None;
                if let Some(video) = self.video.as_ref() {
                    self.status.video = Some(Self::video_protocol_status(
                        video.status(),
                        operation_id,
                        seek_operation_id,
                        show_id,
                    ));
                }
                self.dirty = true;
                jlog!(
                    "[AgentShow] VIDEO_COMMAND_APPLIED operation={operation_id} show={show_id} control={control:?} source=runtime"
                );
            }
            Err(error) => {
                agent.reject_presentation(session_id, operation_id, show_id, error);
            }
        }
    }
}
