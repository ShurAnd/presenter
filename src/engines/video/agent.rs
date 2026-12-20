//! Agent-side runtime удалённого видео.
//!
//! Runtime не содержит второго видеодвижка: он оборачивает существующий
//! `video::Video` (libmpv/MFPlay) и добавляет абсолютные команды, подтверждение
//! фактического состояния, mute и подтверждаемое освобождение worker.

use crate::*;
use crate::engines::video::{Video, VideoEvent};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
#[cfg(test)]
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

/// Освобождение видео не считается подтверждённым по тайм-ауту; по истечении
/// срока watcher просто завершается без сигнала, и AgentShow фиксирует ошибку.
const VIDEO_RELEASE_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum VideoRuntimeState {
    Preparing,
    Ready,
    Playing,
    Paused,
    Stopped,
    Ended,
    Closing,
    Closed,
    Failed
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct VideoRuntimeStatus {
    pub generation: u64,
    pub material_sha256: String,
    pub state: VideoRuntimeState,
    pub duration: Option<f64>,
    pub position: Option<f64>,
    pub muted_desired: bool,
    pub muted_confirmed: Option<bool>,
    pub mute_error: Option<String>,
    pub error: Option<String>,
    /// HWND нативного окна видео, если движок его предоставляет.
    pub hwnd: Option<isize>
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum VideoRuntimeEvent {
    State(VideoRuntimeState),
    Mute {
        desired: bool,
        confirmed: Option<bool>,
        error: Option<String>
    },
    Closed
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum VideoCommand {
    Start,
    Pause,
    Resume,
    Stop,
    Restart { operation_id: u64 },
    SetMuted(bool),
    Seek { operation_id: u64, position: f64 }
}

/// Последнее абсолютное намерение оператора. Поздние события движка не
/// считаются подтверждением новой команды и корректируются по этому значению.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PlayIntent {
    Play,
    Pause,
    Stop
}

trait VideoBackend: Send {
    fn set_rect(&self, _x: i32, _y: i32, _width: i32, _height: i32) {}
    fn start(&self);
    fn pause(&self);
    fn resume(&self);
    fn stop(&self);
    fn restart(&self);
    fn set_muted(&self, muted: bool);
    fn seek_to(&self, position: f64);
    fn close(&self);
}

impl VideoBackend for Video {
    fn set_rect(&self, x: i32, y: i32, width: i32, height: i32) {
        Video::set_rect(self, x, y, width, height);
    }
    fn start(&self) { self.play(); }
    fn pause(&self) { Video::pause(self); }
    fn resume(&self) { Video::resume(self); }
    fn stop(&self) { Video::stop(self); }
    fn restart(&self) { Video::restart(self); }
    fn set_muted(&self, muted: bool) { Video::set_muted(self, muted); }
    fn seek_to(&self, position: f64) { Video::seek_to(self, position); }
    fn close(&self) { Video::close(self); }
}

pub(crate) struct VideoRuntime {
    backend: Option<Box<dyn VideoBackend>>,
    rx: Option<Receiver<VideoEvent>>,
    status: VideoRuntimeStatus,
    last_restart_operation: Option<u64>,
    last_seek_operation: Option<u64>,
    muted_pending: Option<bool>,
    /// Последнее абсолютное намерение Start/Resume, Pause или Stop.
    intent: PlayIntent,
    /// Start/Resume/Restart отправлен и ещё не подтверждён фактическим Playing.
    play_pending: bool,
    /// Корректирующая команда уже отправлена; ждём следующий Pos, чтобы не
    /// заполнять очередь движка повторами.
    correction_pending: bool,
    closed: bool,
    target_rect: Option<(i32, i32, i32, i32)>,
}

impl VideoRuntime {
    pub(crate) fn new(
        generation: u64,
        material_sha256: &str,
        path: PathBuf,
        rect: Option<(i32, i32, i32, i32)>,
        muted: bool
    ) -> Result<Self, String> {
        let (tx, rx) = channel();
        let video = Video::start_prepared(&path, false, rect, muted, move |event| {
            let _ = tx.send(event);
        });
        let mut runtime = Self::with_backend(
            generation,
            material_sha256,
            Box::new(video),
            rx,
            muted
        );
        runtime.target_rect = rect;
        Ok(runtime)
    }

    fn with_backend(
        generation: u64,
        material_sha256: &str,
        backend: Box<dyn VideoBackend>,
        rx: Receiver<VideoEvent>,
        muted: bool
    ) -> Self {
        Self {
            backend: Some(backend),
            rx: Some(rx),
            status: VideoRuntimeStatus {
                generation,
                material_sha256: material_sha256.to_string(),
                state: VideoRuntimeState::Preparing,
                duration: None,
                position: None,
                muted_desired: muted,
                muted_confirmed: None,
                mute_error: None,
                error: None,
                hwnd: None
            },
            last_restart_operation: None,
            last_seek_operation: None,
            muted_pending: None,
            intent: PlayIntent::Stop,
            play_pending: false,
            correction_pending: false,
            closed: false,
            target_rect: None,
        }
    }

    pub(crate) fn set_target_rect(&mut self, rect: Option<(i32, i32, i32, i32)>) {
        if self.target_rect == rect {
            return;
        }
        self.target_rect = rect;
        if let (Some(backend), Some((x, y, width, height))) = (self.backend.as_ref(), rect) {
            backend.set_rect(x, y, width, height);
        }
    }

    pub(crate) fn status(&self) -> &VideoRuntimeStatus {
        &self.status
    }

    pub(crate) fn poll(&mut self) -> Vec<VideoRuntimeEvent> {
        let mut events = Vec::new();
        let mut pending = Vec::new();
        if let Some(rx) = self.rx.as_ref() {
            while let Ok(event) = rx.try_recv() {
                pending.push(event);
            }
        }
        for event in pending {
            match event {
                VideoEvent::Window(hwnd) => {
                    self.status.hwnd = (hwnd != 0).then_some(hwnd);
                }
                VideoEvent::Ready(duration) => {
                    self.status.duration = Some(duration);
                    self.status.position = Some(0.0);
                    self.status.error = None;
                    self.set_state(VideoRuntimeState::Ready, &mut events);
                }
                VideoEvent::Pos { pos, dur, playing } => {
                    self.status.position = Some(pos);
                    self.status.duration = Some(dur);
                    // Поздний Pos не подтверждает новую команду. Если фактическое
                    // воспроизведение противоречит последнему намерению оператора,
                    // отправляем одну корректирующую команду и ждём следующий Pos.
                    if !self.correction_pending && self.status.state != VideoRuntimeState::Preparing {
                        match self.intent {
                            PlayIntent::Play => {
                                if playing {
                                    self.play_pending = false;
                                    self.correction_pending = false;
                                } else if !self.play_pending
                                    && matches!(
                                        self.status.state,
                                        VideoRuntimeState::Playing
                                            | VideoRuntimeState::Paused
                                            | VideoRuntimeState::Stopped
                                            | VideoRuntimeState::Ended
                                    )
                                {
                                    // Resume/Start уже отправлен и подтверждения
                                    // ещё нет: ждём следующий Pos, не дублируем.
                                    if let Ok(backend) = self.backend() {
                                        backend.resume();
                                        self.correction_pending = true;
                                    }
                                }
                            }
                            PlayIntent::Pause => {
                                if !playing {
                                    self.correction_pending = false;
                                } else if matches!(
                                    self.status.state,
                                    VideoRuntimeState::Ready | VideoRuntimeState::Playing
                                ) {
                                    if let Ok(backend) = self.backend() {
                                        backend.pause();
                                        self.correction_pending = true;
                                    }
                                }
                            }
                            PlayIntent::Stop => {
                                if !playing {
                                    self.correction_pending = false;
                                } else if matches!(
                                    self.status.state,
                                    VideoRuntimeState::Ready | VideoRuntimeState::Playing
                                ) {
                                    if let Ok(backend) = self.backend() {
                                        backend.stop();
                                        self.correction_pending = true;
                                    }
                                }
                            }
                        }
                    }
                    let next = match self.status.state {
                        VideoRuntimeState::Preparing => VideoRuntimeState::Preparing,
                        VideoRuntimeState::Ready => {
                            if playing { VideoRuntimeState::Playing } else { VideoRuntimeState::Ready }
                        }
                        VideoRuntimeState::Playing | VideoRuntimeState::Paused => {
                            if playing { VideoRuntimeState::Playing } else { VideoRuntimeState::Paused }
                        }
                        VideoRuntimeState::Ended | VideoRuntimeState::Stopped
                            if self.intent == PlayIntent::Play =>
                        {
                            if playing { VideoRuntimeState::Playing } else { VideoRuntimeState::Paused }
                        }
                        other => other
                    };
                    self.set_state(next, &mut events);
                }
                VideoEvent::Ended => {
                    self.status.position = Some(0.0);
                    if self.intent == PlayIntent::Play
                        && self.play_pending
                        && self.status.state == VideoRuntimeState::Playing
                    {
                        // Завершение прежнего проигрывания, пока Restart ещё не
                        // подтверждён. Не превращаем это в окончательный Ended.
                        self.correction_pending = false;
                    } else {
                        self.intent = PlayIntent::Stop;
                        self.play_pending = false;
                        self.correction_pending = false;
                        self.set_state(VideoRuntimeState::Ended, &mut events);
                    }
                }
                VideoEvent::Stopped => {
                    self.status.position = Some(0.0);
                    if self.intent == PlayIntent::Play && self.play_pending {
                        // Stop завершился раньше следующего Start; ждём Pos и
                        // продолжаем добиваться последнего намерения Play.
                        self.correction_pending = false;
                    } else {
                        self.intent = PlayIntent::Stop;
                        self.play_pending = false;
                        self.correction_pending = false;
                    }
                    self.set_state(VideoRuntimeState::Stopped, &mut events);
                }
                VideoEvent::Mute { desired, confirmed, error } => {
                    if desired == self.status.muted_desired {
                        self.muted_pending = None;
                    }
                    self.status.muted_confirmed = confirmed;
                    self.status.mute_error = error.clone();
                    events.push(VideoRuntimeEvent::Mute { desired, confirmed, error });
                }
                VideoEvent::KeySpace | VideoEvent::KeySeek(_) => {
                    // Клавиши операторского окна не управляют удалённым Agent.
                }
                VideoEvent::Error(error) => {
                    self.status.error = Some(error);
                    self.intent = PlayIntent::Stop;
                    self.play_pending = false;
                    self.correction_pending = false;
                    self.set_state(VideoRuntimeState::Failed, &mut events);
                }
                VideoEvent::Closed => {
                    self.closed = true;
                    self.status.hwnd = None;
                    if self.status.state != VideoRuntimeState::Failed {
                        self.set_state(VideoRuntimeState::Closed, &mut events);
                    }
                    events.push(VideoRuntimeEvent::Closed);
                }
            }
        }
        events
    }

    fn set_state(&mut self, state: VideoRuntimeState, events: &mut Vec<VideoRuntimeEvent>) {
        if self.status.state != state {
            self.status.state = state;
            events.push(VideoRuntimeEvent::State(state));
        }
    }

    fn usable(&self) -> Result<(), String> {
        if self.closed || self.status.state == VideoRuntimeState::Closed {
            return Err("видео уже закрыто".into());
        }
        if self.status.state == VideoRuntimeState::Closing {
            return Err("видео закрывается".into());
        }
        if self.status.state == VideoRuntimeState::Failed {
            return Err(self.status.error.clone().unwrap_or_else(|| "видео завершилось ошибкой".into()));
        }
        Ok(())
    }

    fn backend(&self) -> Result<&dyn VideoBackend, String> {
        self.backend.as_deref().ok_or_else(|| "видео уже освобождено".into())
    }

    pub(crate) fn start(&mut self) -> Result<(), String> {
        self.usable()?;
        match self.status.state {
            VideoRuntimeState::Preparing => Err("видео ещё готовится".into()),
            VideoRuntimeState::Playing
                if self.intent == PlayIntent::Play && !self.play_pending =>
            {
                Ok(())
            }
            _ => {
                self.intent = PlayIntent::Play;
                self.play_pending = true;
                self.correction_pending = false;
                self.backend()?.start();
                Ok(())
            }
        }
    }

    pub(crate) fn pause(&mut self) -> Result<(), String> {
        self.usable()?;
        match self.status.state {
            VideoRuntimeState::Playing => {
                self.backend()?.pause();
                self.intent = PlayIntent::Pause;
                self.play_pending = false;
                self.correction_pending = false;
                Ok(())
            }
            VideoRuntimeState::Ready | VideoRuntimeState::Paused | VideoRuntimeState::Stopped | VideoRuntimeState::Ended => {
                self.intent = PlayIntent::Pause;
                self.play_pending = false;
                self.correction_pending = false;
                Ok(())
            }
            VideoRuntimeState::Preparing => Err("видео ещё готовится".into()),
            _ => Err("видео нельзя поставить на паузу".into())
        }
    }

    pub(crate) fn resume(&mut self) -> Result<(), String> {
        self.usable()?;
        match self.status.state {
            VideoRuntimeState::Playing
                if self.intent == PlayIntent::Play && !self.play_pending =>
            {
                Ok(())
            }
            VideoRuntimeState::Preparing => Err("видео ещё готовится".into()),
            VideoRuntimeState::Ready
            | VideoRuntimeState::Paused
            | VideoRuntimeState::Stopped
            | VideoRuntimeState::Ended
            | VideoRuntimeState::Playing => {
                self.backend()?.resume();
                self.intent = PlayIntent::Play;
                self.play_pending = true;
                self.correction_pending = false;
                Ok(())
            }
            _ => Err("видео нельзя продолжить".into())
        }
    }

    pub(crate) fn stop(&mut self) -> Result<(), String> {
        self.usable()?;
        self.intent = PlayIntent::Stop;
        self.play_pending = false;
        if matches!(self.status.state, VideoRuntimeState::Stopped | VideoRuntimeState::Ended) {
            return Ok(());
        }
        self.correction_pending = false;
        self.backend()?.stop();
        Ok(())
    }

    pub(crate) fn restart(&mut self, operation_id: u64) -> Result<(), String> {
        self.usable()?;
        if operation_id != 0 && self.last_restart_operation == Some(operation_id) {
            return Ok(());
        }
        if self.status.state == VideoRuntimeState::Preparing {
            return Err("видео ещё готовится".into());
        }
        if operation_id != 0 {
            self.last_restart_operation = Some(operation_id);
        }
        self.intent = PlayIntent::Play;
        self.play_pending = true;
        self.correction_pending = false;
        self.backend()?.restart();
        Ok(())
    }

    /// Абсолютная перемотка. Сохраняет Play/Pause intent, не меняет mute.
    /// Повтор operation_id не отправляется в движок.
    pub(crate) fn seek(&mut self, operation_id: u64, position: f64) -> Result<(), String> {
        self.usable()?;
        if !position.is_finite() || position < 0.0 || position > 86_400.0 {
            return Err("некорректная позиция перемотки видео".into());
        }
        if self.status.state == VideoRuntimeState::Preparing {
            return Err("видео ещё готовится".into());
        }
        if self.closed || self.status.state == VideoRuntimeState::Closing {
            return Err("видео закрывается".into());
        }
        if operation_id != 0 && self.last_seek_operation == Some(operation_id) {
            return Ok(());
        }
        let target = self
            .status
            .duration
            .filter(|duration| duration.is_finite() && *duration > 0.0)
            .map_or(position, |duration| position.min(duration));
        if operation_id != 0 {
            self.last_seek_operation = Some(operation_id);
        }
        self.correction_pending = false;
        self.backend()?.seek_to(target);
        Ok(())
    }

    pub(crate) fn set_muted(&mut self, muted: bool) -> Result<(), String> {        self.usable()?;
        if self.status.muted_desired == muted
            && (self.status.muted_confirmed == Some(muted) || self.muted_pending == Some(muted))
        {
            return Ok(());
        }
        self.status.muted_desired = muted;
        self.muted_pending = Some(muted);
        self.status.mute_error = None;
        self.backend()?.set_muted(muted);
        Ok(())
    }

    pub(crate) fn stop_async(self) -> Option<Receiver<()>> {
        self.stop_async_with_timeout(VIDEO_RELEASE_TIMEOUT)
    }

    fn stop_async_with_timeout(mut self, timeout: Duration) -> Option<Receiver<()>> {
        if self.closed {
            return None;
        }
        let Some(backend) = self.backend.take() else { return None };
        let Some(rx) = self.rx.take() else { return None };
        if self.status.state != VideoRuntimeState::Failed {
            self.status.state = VideoRuntimeState::Closing;
        }
        backend.close();
        let (done_tx, done_rx) = channel();
        let spawned = std::thread::Builder::new()
            .name("agent-video-release".into())
            .spawn(move || {
                let deadline = Instant::now() + timeout;
                loop {
                    match rx.recv_timeout(Duration::from_millis(100)) {
                        Ok(VideoEvent::Closed) => {
                            let _ = done_tx.send(());
                            return;
                        }
                        Ok(_) => {}
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout)
                            if Instant::now() >= deadline => return,
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return
                    }
                }
            });
        if let Err(error) = spawned {
            jlog!("[AgentVideo] RELEASE_WATCHER_FAILED reason={error}");
        }
        Some(done_rx)
    }
}

#[cfg(test)]
pub(crate) struct AgentTestBackend {
    pub commands: Arc<std::sync::Mutex<Vec<&'static str>>>
}

#[cfg(test)]
impl VideoBackend for AgentTestBackend {
    fn start(&self) { self.commands.lock().unwrap().push("start"); }
    fn pause(&self) { self.commands.lock().unwrap().push("pause"); }
    fn resume(&self) { self.commands.lock().unwrap().push("resume"); }
    fn stop(&self) { self.commands.lock().unwrap().push("stop"); }
    fn restart(&self) { self.commands.lock().unwrap().push("restart"); }
    fn set_muted(&self, _: bool) { self.commands.lock().unwrap().push("mute"); }
    fn seek_to(&self, _: f64) { self.commands.lock().unwrap().push("seek"); }
    fn close(&self) { self.commands.lock().unwrap().push("close"); }
}

#[cfg(test)]
pub(crate) fn test_runtime(
    generation: u64,
    material_sha256: &str,
    muted: bool
) -> (VideoRuntime, Sender<VideoEvent>, Arc<std::sync::Mutex<Vec<&'static str>>>) {
    let (tx, rx) = channel();
    let commands = Arc::new(std::sync::Mutex::new(Vec::new()));
    let runtime = VideoRuntime::with_backend(
        generation,
        material_sha256,
        Box::new(AgentTestBackend { commands: commands.clone() }),
        rx,
        muted
    );
    (runtime, tx, commands)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Debug, PartialEq)]
    enum MockCommand {
        Start,
        Pause,
        Resume,
        Stop,
        Restart,
        SetMuted(bool),
        Seek(f64),
        Close
    }

    struct MockBackend {
        commands: Arc<Mutex<Vec<MockCommand>>>
    }

    impl MockBackend {
        fn push(&self, command: MockCommand) {
            self.commands.lock().unwrap().push(command);
        }
    }

    impl VideoBackend for MockBackend {
        fn start(&self) { self.push(MockCommand::Start); }
        fn pause(&self) { self.push(MockCommand::Pause); }
        fn resume(&self) { self.push(MockCommand::Resume); }
        fn stop(&self) { self.push(MockCommand::Stop); }
        fn restart(&self) { self.push(MockCommand::Restart); }
        fn set_muted(&self, muted: bool) { self.push(MockCommand::SetMuted(muted)); }
        fn seek_to(&self, position: f64) { self.push(MockCommand::Seek(position)); }
        fn close(&self) { self.push(MockCommand::Close); }
    }

    struct TestRuntime {
        runtime: VideoRuntime,
        commands: Arc<Mutex<Vec<MockCommand>>>,
        events: Sender<VideoEvent>
    }

    fn runtime(muted: bool) -> TestRuntime {
        let (tx, rx) = channel();
        let commands = Arc::new(Mutex::new(Vec::new()));
        let backend = MockBackend { commands: commands.clone() };
        TestRuntime {
            runtime: VideoRuntime::with_backend(1, &"a".repeat(64), Box::new(backend), rx, muted),
            commands,
            events: tx
        }
    }

    fn commands(runtime: &TestRuntime) -> Vec<MockCommand> {
        runtime.commands.lock().unwrap().clone()
    }

    fn ready(runtime: &mut TestRuntime) {
        runtime.events.send(VideoEvent::Ready(10.0)).unwrap();
        let events = runtime.runtime.poll();
        assert!(events.contains(&VideoRuntimeEvent::State(VideoRuntimeState::Ready)));
    }

    #[test]
    fn window_priority_survives_ready_pause_stop_restart_and_ended() {
        let mut t = runtime(false);
        t.events.send(VideoEvent::Window(100)).unwrap();
        t.runtime.poll();
        assert_eq!(t.runtime.status().hwnd, Some(100));
        ready(&mut t);
        assert_eq!(t.runtime.status().state, VideoRuntimeState::Ready);

        t.runtime.start().unwrap();
        t.events.send(VideoEvent::Pos { pos: 1.0, dur: 10.0, playing: true }).unwrap();
        t.runtime.poll();
        assert_eq!(t.runtime.status().state, VideoRuntimeState::Playing);
        t.runtime.pause().unwrap();
        t.events.send(VideoEvent::Pos { pos: 1.0, dur: 10.0, playing: false }).unwrap();
        t.runtime.poll();
        assert_eq!(t.runtime.status().state, VideoRuntimeState::Paused);
        t.runtime.stop().unwrap();
        t.events.send(VideoEvent::Stopped).unwrap();
        t.runtime.poll();
        assert_eq!(t.runtime.status().state, VideoRuntimeState::Stopped);
        t.runtime.restart(84).unwrap();
        t.events.send(VideoEvent::Pos { pos: 0.1, dur: 10.0, playing: true }).unwrap();
        t.runtime.poll();
        assert_eq!(t.runtime.status().state, VideoRuntimeState::Playing);
        t.events.send(VideoEvent::Ended).unwrap();
        t.runtime.poll();
        assert_eq!(t.runtime.status().state, VideoRuntimeState::Ended);
        assert_eq!(t.runtime.status().hwnd, Some(100), "все состояния сохраняют владение фоном");

        t.events.send(VideoEvent::Window(200)).unwrap();
        t.runtime.poll();
        assert_eq!(t.runtime.status().hwnd, Some(200), "loop spare становится активным HWND");
        t.events.send(VideoEvent::Closed).unwrap();
        t.runtime.poll();
        assert_eq!(t.runtime.status().hwnd, None);
        assert_eq!(t.runtime.status().state, VideoRuntimeState::Closed);
    }

    #[test]
    fn error_releases_window_only_after_actual_closed() {
        let mut t = runtime(false);
        t.events.send(VideoEvent::Window(300)).unwrap();
        t.events.send(VideoEvent::Error("decoder failed".into())).unwrap();
        t.runtime.poll();
        assert_eq!(t.runtime.status().state, VideoRuntimeState::Failed);
        assert_eq!(t.runtime.status().hwnd, Some(300));
        t.events.send(VideoEvent::Closed).unwrap();
        t.runtime.poll();
        assert_eq!(t.runtime.status().hwnd, None, "Closed освобождает приоритет фона");
    }

    #[test]
    fn prepare_is_ready_without_play_and_start_is_absolute() {
        let mut t = runtime(false);
        ready(&mut t);
        assert!(commands(&t).is_empty(), "Prepare не запускает playback");
        t.runtime.start().unwrap();
        t.runtime.start().unwrap();
        assert_eq!(commands(&t), vec![MockCommand::Start, MockCommand::Start]);
        t.events.send(VideoEvent::Pos { pos: 1.0, dur: 10.0, playing: true }).unwrap();
        t.runtime.poll();
        assert_eq!(t.runtime.status().state, VideoRuntimeState::Playing);
        t.runtime.start().unwrap();
        assert_eq!(commands(&t).len(), 2, "Start уже играющего видео не перезапускает его");
    }

    #[test]
    fn pause_and_resume_are_not_toggle() {
        let mut t = runtime(false);
        ready(&mut t);
        t.runtime.start().unwrap();
        t.events.send(VideoEvent::Pos { pos: 1.0, dur: 10.0, playing: true }).unwrap();
        t.runtime.poll();
        t.runtime.pause().unwrap();
        t.events.send(VideoEvent::Pos { pos: 1.0, dur: 10.0, playing: false }).unwrap();
        t.runtime.poll();
        t.runtime.pause().unwrap();
        assert_eq!(commands(&t), vec![MockCommand::Start, MockCommand::Pause]);
        assert_eq!(t.runtime.status().state, VideoRuntimeState::Paused);
        t.runtime.resume().unwrap();
        t.events.send(VideoEvent::Pos { pos: 1.2, dur: 10.0, playing: true }).unwrap();
        t.runtime.poll();
        t.runtime.resume().unwrap();
        assert_eq!(commands(&t), vec![MockCommand::Start, MockCommand::Pause, MockCommand::Resume]);
        assert_eq!(t.runtime.status().state, VideoRuntimeState::Playing);
    }

    #[test]
    fn absolute_seek_is_clamped_and_duplicate_operation_is_not_reapplied() {
        let mut t = runtime(false);
        t.events.send(VideoEvent::Ready(10.0)).unwrap();
        t.runtime.poll();
        t.runtime.start().unwrap();
        t.events.send(VideoEvent::Pos { pos: 2.0, dur: 10.0, playing: true }).unwrap();
        t.runtime.poll();
        t.runtime.seek(41, 999.0).unwrap();
        assert_eq!(commands(&t).last(), Some(&MockCommand::Seek(10.0)));
        let count = commands(&t).len();
        t.runtime.seek(41, 5.0).unwrap();
        assert_eq!(commands(&t).len(), count, "повтор operation_id не перематывает");
        t.runtime.seek(42, -1.0).unwrap_err();
        assert_eq!(t.runtime.status().state, VideoRuntimeState::Playing);
    }

    #[test]
    fn pause_before_start_confirmation_applies_after_playing_event() {
        let mut t = runtime(false);
        ready(&mut t);
        t.runtime.start().unwrap();
        t.runtime.pause().unwrap();
        assert_eq!(commands(&t), vec![MockCommand::Start], "пауза до Playing не запускает второй playback");
        t.events.send(VideoEvent::Pos { pos: 0.1, dur: 10.0, playing: true }).unwrap();
        t.runtime.poll();
        assert_eq!(commands(&t), vec![MockCommand::Start, MockCommand::Pause]);
        t.events.send(VideoEvent::Pos { pos: 0.2, dur: 10.0, playing: false }).unwrap();
        t.runtime.poll();
        assert_eq!(t.runtime.status().state, VideoRuntimeState::Paused);
    }

    #[test]
    fn resume_before_pause_confirmation_keeps_last_intent_playing() {
        let mut t = runtime(false);
        ready(&mut t);
        t.runtime.start().unwrap();
        t.events.send(VideoEvent::Pos { pos: 0.1, dur: 10.0, playing: true }).unwrap();
        t.runtime.poll();
        t.runtime.pause().unwrap();
        t.runtime.resume().unwrap();
        assert_eq!(
            commands(&t),
            vec![MockCommand::Start, MockCommand::Pause, MockCommand::Resume],
            "Resume после неподтверждённой паузы не должен молча теряться"
        );
        t.events.send(VideoEvent::Pos { pos: 0.2, dur: 10.0, playing: false }).unwrap();
        t.runtime.poll();
        assert_eq!(
            t.runtime.intent,
            PlayIntent::Play,
            "поздняя пауза не отменяет последнее намерение Resume"
        );
        t.events.send(VideoEvent::Pos { pos: 0.3, dur: 10.0, playing: true }).unwrap();
        t.runtime.poll();
        assert_eq!(t.runtime.status().state, VideoRuntimeState::Playing);
    }

    #[test]
    fn start_after_stop_before_confirmation_wins() {
        let mut t = runtime(false);
        ready(&mut t);
        t.runtime.start().unwrap();
        t.runtime.stop().unwrap();
        t.runtime.start().unwrap();
        assert_eq!(
            commands(&t),
            vec![MockCommand::Start, MockCommand::Stop, MockCommand::Start],
            "Start после Stop не должен игнорироваться из-за прежнего Playing"
        );
        t.events.send(VideoEvent::Stopped).unwrap();
        t.runtime.poll();
        assert_eq!(t.runtime.status().state, VideoRuntimeState::Stopped);
        t.events.send(VideoEvent::Pos { pos: 0.1, dur: 10.0, playing: true }).unwrap();
        t.runtime.poll();
        assert_eq!(t.runtime.status().state, VideoRuntimeState::Playing);
    }

    #[test]
    fn stale_ended_does_not_cancel_restart_intent() {
        let mut t = runtime(false);
        ready(&mut t);
        t.runtime.start().unwrap();
        t.events.send(VideoEvent::Pos { pos: 1.0, dur: 10.0, playing: true }).unwrap();
        t.runtime.poll();
        t.runtime.restart(3).unwrap();
        t.events.send(VideoEvent::Ended).unwrap();
        t.runtime.poll();
        assert_eq!(
            t.runtime.status().state,
            VideoRuntimeState::Playing,
            "Ended прежнего проигрывания не отменяет новый Restart"
        );
        t.events.send(VideoEvent::Pos { pos: 0.1, dur: 10.0, playing: true }).unwrap();
        t.runtime.poll();
        assert_eq!(t.runtime.status().state, VideoRuntimeState::Playing);
    }

    #[test]
    fn stop_is_idempotent_and_restart_deduplicates_operation() {
        let mut t = runtime(true);
        ready(&mut t);
        t.runtime.start().unwrap();
        t.events.send(VideoEvent::Pos { pos: 2.0, dur: 10.0, playing: true }).unwrap();
        t.runtime.poll();
        t.runtime.stop().unwrap();
        t.events.send(VideoEvent::Stopped).unwrap();
        t.runtime.poll();
        assert_eq!(t.runtime.status().state, VideoRuntimeState::Stopped);
        t.runtime.stop().unwrap();
        assert_eq!(commands(&t), vec![MockCommand::Start, MockCommand::Stop]);

        t.runtime.restart(7).unwrap();
        t.runtime.restart(7).unwrap();
        assert_eq!(commands(&t), vec![MockCommand::Start, MockCommand::Stop, MockCommand::Restart]);
        t.events.send(VideoEvent::Pos { pos: 0.2, dur: 10.0, playing: true }).unwrap();
        t.runtime.poll();
        assert_eq!(t.runtime.status().state, VideoRuntimeState::Playing);
        t.runtime.restart(8).unwrap();
        assert_eq!(commands(&t), vec![MockCommand::Start, MockCommand::Stop, MockCommand::Restart, MockCommand::Restart]);
    }

    #[test]
    fn natural_end_does_not_auto_play_and_explicit_restart_works() {
        let mut t = runtime(false);
        ready(&mut t);
        t.runtime.start().unwrap();
        t.events.send(VideoEvent::Ended).unwrap();
        t.runtime.poll();
        assert_eq!(t.runtime.status().state, VideoRuntimeState::Ended);
        assert_eq!(t.runtime.status().position, Some(0.0));
        assert_eq!(commands(&t), vec![MockCommand::Start], "Ended не запускает повтор");
        t.runtime.start().unwrap();
        t.runtime.poll();
        assert_eq!(commands(&t), vec![MockCommand::Start, MockCommand::Start]);
    }

    #[test]
    fn mute_defaults_to_enabled_and_keeps_desired_and_confirmed() {
        let mut t = runtime(false);
        assert!(!t.runtime.status().muted_desired);
        ready(&mut t);
        t.events.send(VideoEvent::Mute { desired: false, confirmed: Some(false), error: None }).unwrap();
        t.runtime.poll();
        assert_eq!(t.runtime.status().muted_confirmed, Some(false));
        t.runtime.set_muted(true).unwrap();
        t.runtime.set_muted(true).unwrap();
        assert_eq!(commands(&t), vec![MockCommand::SetMuted(true)]);
        t.events.send(VideoEvent::Mute { desired: true, confirmed: Some(true), error: None }).unwrap();
        t.runtime.poll();
        assert_eq!(t.runtime.status().muted_confirmed, Some(true));
        // Mute сохраняется при Stop/Restart в пределах текущего runtime.
        t.runtime.stop().unwrap();
        t.events.send(VideoEvent::Stopped).unwrap();
        t.runtime.poll();
        t.runtime.restart(1).unwrap();
        assert_eq!(commands(&t), vec![MockCommand::SetMuted(true), MockCommand::Stop, MockCommand::Restart]);
        assert_eq!(t.runtime.status().muted_desired, true);
    }

    #[test]
    fn explicit_unmute_before_confirmation_reaches_backend() {
        let mut t = runtime(false);
        // Новый runtime ещё не подтвердил звук. Явный Unmute оператора должен
        // действительно дойти до движка, а не остаться только флагом.
        t.runtime.set_muted(false).unwrap();
        assert_eq!(commands(&t), vec![MockCommand::SetMuted(false)]);
        t.events
            .send(VideoEvent::Mute {
                desired: false,
                confirmed: Some(false),
                error: None,
            })
            .unwrap();
        t.runtime.poll();
        assert_eq!(t.runtime.status().muted_confirmed, Some(false));
        // Повторное подтверждённое состояние не дублирует команду.
        t.runtime.set_muted(false).unwrap();
        assert_eq!(commands(&t), vec![MockCommand::SetMuted(false)]);
    }

    #[test]
    fn mute_can_be_set_before_ready_and_during_pause() {
        let mut t = runtime(false);
        t.runtime.set_muted(true).unwrap();
        assert_eq!(commands(&t), vec![MockCommand::SetMuted(true)]);
        ready(&mut t);
        t.events.send(VideoEvent::Mute { desired: true, confirmed: Some(true), error: None }).unwrap();
        t.runtime.poll();
        t.runtime.start().unwrap();
        t.events.send(VideoEvent::Pos { pos: 1.0, dur: 10.0, playing: true }).unwrap();
        t.runtime.poll();
        t.runtime.pause().unwrap();
        t.events.send(VideoEvent::Pos { pos: 1.0, dur: 10.0, playing: false }).unwrap();
        t.runtime.poll();
        let position = t.runtime.status().position;
        t.runtime.set_muted(false).unwrap();
        t.events.send(VideoEvent::Mute { desired: false, confirmed: Some(false), error: None }).unwrap();
        t.runtime.poll();
        assert_eq!(t.runtime.status().state, VideoRuntimeState::Paused);
        assert_eq!(t.runtime.status().position, position, "mute не меняет позицию");
        assert_eq!(t.runtime.status().muted_confirmed, Some(false));
    }

    #[test]
    fn mute_error_is_reported_without_claiming_confirmation() {
        let mut t = runtime(false);
        ready(&mut t);
        t.runtime.set_muted(true).unwrap();
        t.events.send(VideoEvent::Mute {
            desired: true,
            confirmed: None,
            error: Some("engine mute failed".into())
        }).unwrap();
        t.runtime.poll();
        assert_eq!(t.runtime.status().muted_confirmed, None);
        assert!(t.runtime.status().mute_error.as_deref().unwrap_or("").contains("mute"));
        assert_eq!(t.runtime.status().state, VideoRuntimeState::Ready, "ошибка звука не останавливает видео");
    }

    #[test]
    fn late_generation_events_are_ignored_by_new_runtime() {
        let old = runtime(false);
        let old_events = old.events.clone();
        let mut new = runtime(false);
        ready(&mut new);
        old_events.send(VideoEvent::Pos { pos: 9.0, dur: 10.0, playing: true }).unwrap();
        // Старый runtime не опрашивается; новый не получает старые события.
        assert_eq!(new.runtime.status().state, VideoRuntimeState::Ready);
        assert_eq!(new.runtime.status().position, Some(0.0));
    }

    #[test]
    fn close_waits_for_closed_and_timeout_is_not_confirmation() {
        let mut t = runtime(false);
        ready(&mut t);
        t.runtime.start().unwrap();
        t.events.send(VideoEvent::Pos { pos: 2.0, dur: 10.0, playing: true }).unwrap();
        t.runtime.poll();
        let commands_log = t.commands.clone();
        let done = t.runtime.stop_async_with_timeout(Duration::from_millis(100)).expect("release receiver");
        let deadline = Instant::now() + Duration::from_secs(1);
        while commands_log.lock().unwrap().len() < 2 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            commands_log.lock().unwrap().clone(),
            vec![MockCommand::Start, MockCommand::Close]
        );
        // Нет Closed: watcher обязан завершиться без успешного сигнала.
        let start = Instant::now();
        assert!(done.recv_timeout(Duration::from_secs(1)).is_err());
        assert!(start.elapsed() < Duration::from_secs(1));

        let mut t = runtime(false);
        ready(&mut t);
        let commands_log = t.commands.clone();
        let done = t.runtime.stop_async_with_timeout(Duration::from_secs(1)).expect("release receiver");
        let deadline = Instant::now() + Duration::from_secs(1);
        while commands_log.lock().unwrap().is_empty() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        t.events.send(VideoEvent::Closed).unwrap();
        assert!(done.recv_timeout(Duration::from_secs(1)).is_ok());
    }

    #[test]
    #[ignore = "real Windows media engine and short video; run explicitly with PRESENTATOR_STAGE12_NATIVE=I_UNDERSTAND"]
    fn stage641_native_video_runtime_natural_end_does_not_replay() {
        assert_eq!(
            std::env::var("PRESENTATOR_STAGE12_NATIVE").ok().as_deref(),
            Some("I_UNDERSTAND")
        );
        let path = std::env::var_os("TEST_VIDEO").map(PathBuf::from).unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/stage12_video.mp4")
        });
        let mut runtime = VideoRuntime::new(
            6403,
            &"c".repeat(64),
            path,
            Some((-3500, -3500, 160, 90)),
            false
        ).unwrap();
        wait_state(&mut runtime, VideoRuntimeState::Ready, Duration::from_secs(20));
        runtime.start().unwrap();
        wait_state(&mut runtime, VideoRuntimeState::Ended, Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(300));
        runtime.poll();
        assert_eq!(runtime.status().state, VideoRuntimeState::Ended);
        let done = runtime.stop_async().expect("release confirmation");
        assert!(done.recv_timeout(Duration::from_secs(15)).is_ok());
    }

    #[test]
    #[ignore = "real Windows media engine; run explicitly with PRESENTATOR_STAGE12_NATIVE=I_UNDERSTAND"]
    fn stage641_native_video_runtime_invalid_file_fails_without_ready() {
        assert_eq!(
            std::env::var("PRESENTATOR_STAGE12_NATIVE").ok().as_deref(),
            Some("I_UNDERSTAND")
        );
        let path = std::env::temp_dir().join(format!("presentator_bad_video_{}.mp4", crate::network::net::unique_prefix()));
        std::fs::write(&path, b"not a video").unwrap();
        let mut runtime = VideoRuntime::new(
            6402,
            &"b".repeat(64),
            path.clone(),
            Some((-3500, -3500, 160, 90)),
            false
        ).unwrap();
        let deadline = Instant::now() + Duration::from_secs(25);
        loop {
            runtime.poll();
            if runtime.status().state == VideoRuntimeState::Failed {
                break;
            }
            assert!(Instant::now() < deadline, "invalid media did not fail: {:?}", runtime.status());
            std::thread::sleep(Duration::from_millis(25));
        }
        assert!(runtime.status().error.as_deref().is_some_and(|error| !error.trim().is_empty()));
        assert_ne!(runtime.status().state, VideoRuntimeState::Playing);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    #[ignore = "real Windows media engine and short video; run explicitly with PRESENTATOR_STAGE12_NATIVE=I_UNDERSTAND"]
    fn stage641_native_video_runtime_prepare_controls_mute_stop_and_close() {
        assert_eq!(
            std::env::var("PRESENTATOR_STAGE12_NATIVE").ok().as_deref(),
            Some("I_UNDERSTAND")
        );
        let path = std::env::var_os("TEST_VIDEO").map(PathBuf::from).unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/stage12_video.mp4")
        });
        let mut runtime = VideoRuntime::new(
            6401,
            &"a".repeat(64),
            path,
            Some((-3500, -3500, 160, 90)),
            false
        ).unwrap();
        let deadline = Instant::now() + Duration::from_secs(25);
        loop {
            runtime.poll();
            if runtime.status().state == VideoRuntimeState::Ready {
                break;
            }
            assert!(Instant::now() < deadline, "video did not become Ready: {:?}", runtime.status());
            std::thread::sleep(Duration::from_millis(25));
        }
        runtime.start().unwrap();
        wait_state(&mut runtime, VideoRuntimeState::Playing, Duration::from_secs(10));
        runtime.pause().unwrap();
        wait_state(&mut runtime, VideoRuntimeState::Paused, Duration::from_secs(5));
        runtime.resume().unwrap();
        wait_state(&mut runtime, VideoRuntimeState::Playing, Duration::from_secs(5));
        runtime.set_muted(true).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while runtime.status().muted_confirmed != Some(true) && Instant::now() < deadline {
            runtime.poll();
            std::thread::sleep(Duration::from_millis(25));
        }
        assert_eq!(runtime.status().muted_confirmed, Some(true));
        runtime.restart(1).unwrap();
        runtime.restart(1).unwrap(); // повторная доставка не должна сбрасывать снова
        runtime.stop().unwrap();
        wait_state(&mut runtime, VideoRuntimeState::Stopped, Duration::from_secs(5));
        let done = runtime.stop_async().expect("release confirmation");
        assert!(done.recv_timeout(Duration::from_secs(15)).is_ok(), "video Closed not confirmed");
    }

    fn wait_state(runtime: &mut VideoRuntime, expected: VideoRuntimeState, timeout: Duration) {
        let deadline = Instant::now() + timeout;
        loop {
            runtime.poll();
            if runtime.status().state == expected {
                return;
            }
            assert!(Instant::now() < deadline, "state {:?} not reached: {:?}", expected, runtime.status());
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    #[test]
    fn closed_runtime_rejects_commands() {
        let mut t = runtime(false);
        ready(&mut t);
        t.events.send(VideoEvent::Closed).unwrap();
        t.runtime.poll();
        assert_eq!(t.runtime.status().state, VideoRuntimeState::Closed);
        assert!(t.runtime.start().is_err());
        assert!(t.runtime.set_muted(true).is_err());
        assert!(t.runtime.stop_async().is_none());
    }
}
