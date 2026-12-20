//! Встроенный видеопроигрыватель. Основной движок — libmpv (FFmpeg внутри, играет практически
//! любые форматы, вшит в exe, см. `mpv.rs`); если он недоступен — Windows Media Foundation (MFPlay),
//! который есть в самой Windows. Ничего докладывать не нужно.
//!
//! Видео играет в собственном окне на весь экран. Пока окно текущего проигрывателя
//! существует, оно находится над сценой во всех состояниях: подготовлено, играет,
//! на паузе, остановлено или завершено. Фон возвращается только после закрытия окна.
//! При старте и повторе поток проигрывателя поднимает окно текущего видео.
//! Окно видео не забирает фокус: клавиатура по-прежнему управляет сценой.

pub(crate) mod agent;
#[cfg(windows)]
pub(crate) mod mpv;


use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

/// Курсор над видео виден при движении мыши (галочка «Показать курсор»); иначе скрыт.
static SHOW_CURSOR: AtomicBool = AtomicBool::new(false);

pub fn set_cursor(on: bool) {
    SHOW_CURSOR.store(on, Ordering::SeqCst);
}

pub enum VideoEvent {
    /// Актуальное окно основного проигрывателя. Меняется также на стыке loop spare.
    Window(isize),
    /// Видео загружено и готово к запуску; длительность в секундах.
    Ready(f64),
    /// Позиция и длительность в секундах; идёт ли воспроизведение.
    Pos { pos: f64, dur: f64, playing: bool },
    /// Видео доиграло до конца. Окно остаётся над сценой, видео перемотано в начало
    /// и стоит на паузе — снова готово к запуску без повторной загрузки.
    Ended,
    /// Явная остановка: окно остаётся над сценой, позиция сброшена, звук остановлен.
    Stopped,
    /// Подтверждение фактического состояния звука после SetMuted.
    Mute { desired: bool, confirmed: Option<bool>, error: Option<String> },
    /// Одно физическое нажатие Space в активном операторском окне видео.
    KeySpace,
    /// Перемотка из активного операторского окна: -10 или +10 секунд.
    KeySeek(i32),
    /// Worker действительно освободил окно, движок и файловые ресурсы.
    Closed,
    Error(String),
}

enum VCmd {
    Start,
    Raise,
    Repeat(bool),
    Toggle,
    Pause,
    Resume,
    Stop,
    Restart,
    SetMuted(bool),
    SetVisible(bool),
    SetRect(i32, i32, i32, i32),
    Seek(f64),
    SeekTo(f64),
    Quit,
}

/// Пока жив этот объект — видео открыто. При уничтожении проигрыватель и его окно закрываются.
pub struct Video {
    tx: Sender<VCmd>,
    cancel: Arc<AtomicBool>,
    /// Подтверждение фактического завершения worker-потока и окна.
    done: Option<Receiver<()>>,
    #[cfg(windows)]
    thread: u32,
}

impl Video {
    /// `rect` — монитор для показа (физические пиксели); None — основной монитор.
    /// `repeat` — по окончании начинать заново; иначе оставить окно над сценой
    /// и подготовить начало для повторного «старт».
    pub fn start(src: &Path, windowed: bool, rect: Option<(i32, i32, i32, i32)>, repeat: bool, on_event: impl Fn(VideoEvent) + Send + 'static) -> Video {
        Self::start_inner(src, windowed, rect, false, repeat, false, None, on_event)
    }

    /// Подготовить видео без запуска. `muted` применяется до первого кадра и
    /// подтверждается событием `Mute`; сама подготовка не начинает playback.
    pub fn start_prepared(src: &Path, windowed: bool, rect: Option<(i32, i32, i32, i32)>, muted: bool, on_event: impl Fn(VideoEvent) + Send + 'static) -> Video {
        Self::start_inner(src, windowed, rect, false, false, muted, None, on_event)
    }

    /// Независимое окно операторского видео: обычное оконное приложение,
    /// без сцены, fullscreen и глобального TopMost. Звук задаётся отдельно.
    pub fn start_operator(
        src: &Path,
        rect: Option<(i32, i32, i32, i32)>,
        muted: bool,
        on_event: impl Fn(VideoEvent) + Send + 'static
    ) -> Video {
        Self::start_inner(src, true, rect, true, false, muted, None, on_event)
    }

    /// Дочерняя native surface главного Tauri HWND. Тот же worker и тот же
    /// libmpv/MFPlay engine; кадры и аудио не проходят через WebView IPC.
    pub fn start_embedded(
        src: &Path,
        parent: isize,
        muted: bool,
        on_event: impl Fn(VideoEvent) + Send + 'static
    ) -> Video {
        Self::start_inner(src, true, None, true, false, muted, Some(parent), on_event)
    }

    fn start_inner(
        src: &Path,
        windowed: bool,
        rect: Option<(i32, i32, i32, i32)>,
        operator: bool,
        repeat: bool,
        muted: bool,
        embedded_parent: Option<isize>,
        on_event: impl Fn(VideoEvent) + Send + 'static
    ) -> Video {
        let (tx, rx) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let _ = tx.send(VCmd::Repeat(repeat));
        let _ = tx.send(VCmd::SetMuted(muted));
        #[cfg(windows)]
        {
            let (id_tx, id_rx) = channel();
            let (done_tx, done_rx) = channel();
            let src = src.to_path_buf();
            let worker_cancel = cancel.clone();
            std::thread::spawn(move || {
                win::run(&src, windowed, operator, rect, embedded_parent, rx, id_tx, worker_cancel, muted, on_event);
                let _ = done_tx.send(());
            });
            let thread = id_rx.recv().unwrap_or(0);
            win::wake(thread);
            Video { tx, cancel, done: Some(done_rx), thread }
        }
        #[cfg(not(windows))]
        {
            let _ = (src, windowed, operator, rect, embedded_parent, rx, muted);
            on_event(VideoEvent::Error("видео поддерживается только в Windows".into()));
            on_event(VideoEvent::Closed);
            Video { tx, cancel, done: None }
        }
    }

    fn send(&self, command: VCmd) -> presentator_engine_api::ExecutionOutcome {
        use presentator_engine_api::ExecutionOutcome;
        let result = self.tx.send(command);
        #[cfg(windows)]
        win::wake(self.thread);
        match result {
            Ok(()) => ExecutionOutcome::Dispatched,
            Err(error) => ExecutionOutcome::Failed(error.to_string()),
        }
    }

    fn execute(&self, operation: presentator_engine_api::EngineOperation) -> presentator_engine_api::ExecutionOutcome {
        use presentator_engine_api::{EngineOperation, ExecutionOutcome};
        match operation {
            EngineOperation::Close => self.send(VCmd::Quit),
            EngineOperation::Seek { seconds, relative: true } => self.send(VCmd::Seek(seconds)),
            EngineOperation::Seek { seconds, relative: false } => self.send(VCmd::SeekTo(seconds)),
            EngineOperation::Pause => self.send(VCmd::Pause),
            EngineOperation::Resume => self.send(VCmd::Resume),
            EngineOperation::Stop => self.send(VCmd::Stop),
            EngineOperation::Mute(muted) => self.send(VCmd::SetMuted(muted)),
            EngineOperation::Open
            | EngineOperation::Cancel
            | EngineOperation::Next
            | EngineOperation::Previous
            | EngineOperation::Restore(_) => {
                ExecutionOutcome::Failed("операция не поддерживается видеодвижком".into())
            }
        }
    }

    /// Вывести видео поверх сцены и начать воспроизведение.
    pub fn play(&self) {
        let _ = self.send(VCmd::Start);
    }

    /// Поднять активное видео после того, как оператор вернул фокус клавиатуры сцене.
    pub fn raise(&self) {
        let _ = self.send(VCmd::Raise);
    }

    /// Повтор по кругу: включить или выключить (можно и во время воспроизведения).
    pub fn set_repeat(&self, on: bool) {
        let _ = self.send(VCmd::Repeat(on));
    }

    /// Пауза / продолжить.
    pub fn toggle(&self) {
        let _ = self.send(VCmd::Toggle);
    }

    /// Перемотка на `secs` секунд вперёд (или назад, если отрицательно).
    pub fn seek(&self, secs: f64) {
        let _ = self.execute(presentator_engine_api::EngineOperation::Seek { seconds: secs, relative: true });
    }

    pub fn seek_to(&self, secs: f64) {
        let _ = self.execute(presentator_engine_api::EngineOperation::Seek { seconds: secs, relative: false });
    }

    /// Абсолютная пауза: повторный вызов не возобновляет видео.
    pub fn pause(&self) {
        let _ = self.execute(presentator_engine_api::EngineOperation::Pause);
    }

    /// Абсолютное продолжение: повторный вызов не ставит видео на паузу.
    pub fn resume(&self) {
        let _ = self.execute(presentator_engine_api::EngineOperation::Resume);
    }

    /// Остановить воспроизведение и подготовить начало; окно остаётся над фоном.
    pub fn stop(&self) {
        let _ = self.execute(presentator_engine_api::EngineOperation::Stop);
    }

    /// Начать с начала. Идемпотентность по operation_id обеспечивает Agent
    /// VideoRuntime; сам движок выполняет явный restart.
    pub fn restart(&self) {
        let _ = self.send(VCmd::Restart);
    }

    pub fn set_muted(&self, muted: bool) {
        let _ = self.execute(presentator_engine_api::EngineOperation::Mute(muted));
    }

    /// Скрыть/показать именно окно операторского видео без остановки
    /// воспроизведения и без перезапуска движка.
    pub fn set_visible(&self, visible: bool) {
        let _ = self.send(VCmd::SetVisible(visible));
    }

    /// Физические координаты дочерней поверхности в client area главного HWND.
    pub fn set_rect(&self, x: i32, y: i32, width: i32, height: i32) {
        let _ = self.send(VCmd::SetRect(x, y, width, height));
    }

    /// Запросить закрытие и подтверждение `Closed` от worker.
    pub fn close(&self) {
        let _ = self.execute(presentator_engine_api::EngineOperation::Close);
    }

    /// Неблокирующее подтверждение фактического завершения worker-потока.
    /// Используется ShutdownBarrier; само по себе не доказывает освобождение
    /// видеоповерхности, но поток завершается только после Drop Player/окна.
    pub fn stop_async(&mut self) -> Option<Receiver<()>> {
        let _ = self.send(VCmd::Quit);
        self.done.take()
    }
}

impl Drop for Video {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::SeqCst);
        self.send(VCmd::Quit);
    }
}

/// HWND должен по-прежнему принадлежать окну видео этого процесса. Сохранённое
/// значение прежнего runtime не удерживает сцену после уничтожения окна.
pub(crate) fn own_window_valid(hwnd: isize) -> bool {
    #[cfg(windows)]
    {
        unsafe { win::own_window_valid(hwnd) }
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd;
        false
    }
}

pub(crate) fn first_valid_window(
    candidates: impl IntoIterator<Item = isize>,
    mut is_valid: impl FnMut(isize) -> bool
) -> Option<isize> {
    candidates.into_iter().find(|hwnd| *hwnd != 0 && is_valid(*hwnd))
}

/// Единая политика слоя сцены: живое окно активного/завершающегося видео выше,
/// после его исчезновения восстанавливается обычный уровень текущего материала.
pub(crate) fn stage_on_top(normal_top: bool, video_hwnd: Option<isize>) -> bool {
    stage_on_top_with(normal_top, video_hwnd, own_window_valid)
}

pub(crate) fn stage_on_top_with(
    normal_top: bool,
    video_hwnd: Option<isize>,
    is_valid: impl FnOnce(isize) -> bool
) -> bool {
    if video_hwnd.is_some_and(is_valid) {
        false
    } else {
        normal_top
    }
}

// В тестах видео — только канал команд в памяти: mpv, Media Foundation,
// цикл сообщений и нативное окно не запускаются.
#[cfg(test)]
pub(crate) fn mock_for_tests() -> Video {
    let (tx, _rx) = channel::<VCmd>();
    Video { tx, cancel: Arc::new(AtomicBool::new(false)), done: None, #[cfg(windows)] thread: 0 }
}

#[cfg(windows)]
mod win {
    use super::{VCmd, VideoEvent, SHOW_CURSOR};
    use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
    use crate::engines::video::mpv;
    use std::path::Path;
    use std::sync::mpsc::{Receiver, Sender};
    use std::sync::Arc;
    use windows::core::{w, HSTRING, PCWSTR, PROPVARIANT};
    use windows::Win32::Foundation::{BOOL, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::Graphics::Gdi::{GetStockObject, BLACK_BRUSH, HBRUSH};
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::WindowsAndMessaging::*;

    /// Такт опроса движка. Короткий — чтобы конец ролика при повторе замечать сразу (на стыке
    /// последний кадр стоит не дольше такта); чтения свойств mpv дешёвые.
    const TICK_MS: u32 = 25;
    /// С какого места начинается каждый следующий круг повтора. Многие ролики (в том числе
    /// сохранённые из PowerPoint) начинаются с чёрных кадров — на стыке повтора они мелькали
    /// (пользователь, 14.10.2026); их пропускаем. Первый запуск — по-прежнему с самого начала.
    const LOOP_START: f64 = 0.25;
    /// Сколько ждать загрузки файла, прежде чем сообщить об ошибке.
    const OPEN_TIMEOUT_TICKS: u32 = 20_000 / TICK_MS;

    /// Что движок сообщает на очередном такте.
    #[derive(Default)]
    struct Tick {
        /// Файл загружен, первый кадр готов; длительность.
        ready: Option<f64>,
        pos: f64,
        dur: f64,
        playing: bool,
        /// Воспроизведение дошло до конца.
        eof: bool,
        error: Option<String>,
    }

    /// Движок воспроизведения: libmpv или MFPlay.
    trait Engine {
        fn tick(&mut self) -> Tick;
        fn play(&mut self);
        fn pause(&mut self);
        fn toggle(&mut self);
        fn seek(&mut self, secs: f64, relative: bool);
        /// После конца: пауза и на `at` секунд от начала — снова готово к запуску.
        fn rearm(&mut self, at: f64);
        /// Применить mute и вернуть фактически подтверждённое значение.
        fn set_muted(&mut self, muted: bool) -> Result<bool, String>;
        /// Диагностика фактического аудиотракта для журнала Agent.
        fn audio_debug(&self) -> String {
            String::new()
        }
        fn is_playing(&self) -> Option<bool>;
        /// Курсор над видео: виден при движении (сам прячется) или всегда скрыт.
        fn set_cursor(&mut self, _on: bool) {}
    }

    // ------------------------------------------------------------ libmpv

    struct MpvEngine {
        mpv: mpv::Mpv,
        ready: bool,
    }

    impl MpvEngine {
        fn new(hwnd: HWND, src: &Path, muted: bool) -> Result<MpvEngine, String> {
            let wid = (hwnd.0 as isize).to_string();
            // Отладка: PRESENTATOR_MPV_LOG=<файл> — подробный журнал mpv.
            let log = std::env::var("PRESENTATOR_MPV_LOG").ok();
            let mut opts: Vec<(&str, &str)> = Vec::new();
            if let Some(f) = log.as_deref() {
                opts.extend([("log-file", f), ("msg-level", "all=v")]);
            }
            // Отладка: PRESENTATOR_MPV_OPTS="vo=gpu,hwdec=no" — свои опции mpv (поверх наших).
            let extra = std::env::var("PRESENTATOR_MPV_OPTS").unwrap_or_default();
            let extra: Vec<(&str, &str)> = extra.split(',').filter_map(|kv| kv.split_once('=')).collect();
            let mpv = mpv::Mpv::new(&[opts.as_slice(), &[
                ("wid", &wid),
                ("pause", "yes"),     // загружаем и ждём команды «старт»
                ("keep-open", "yes"), // в конце остаёмся на последнем кадре, закрываем сами
                ("hwdec", "auto-safe"),
                ("osc", "no"),
                ("osd-level", "0"),
                ("input-default-bindings", "no"),
                ("input-vo-keyboard", "no"),
                ("input-cursor", "no"),
                ("cursor-autohide", "always"),
                ("audio-display", "no"),
                // Начальное состояние звука задаётся до инициализации, а не
                // только командой SetMuted после загрузки файла.
                ("mute", if muted { "yes" } else { "no" }),
                ("aid", "auto"),
                ("force-window", "yes"),
                ("terminal", "no"),
            ], extra.as_slice()].concat())?;
            mpv.command(&["loadfile", &src.to_string_lossy()])?;
            Ok(MpvEngine { mpv, ready: false })
        }
    }

    impl Engine for MpvEngine {
        fn tick(&mut self) -> Tick {
            let mut t = Tick::default();
            for (id, _, end) in self.mpv.events() {
                match id {
                    mpv::EVENT_PLAYBACK_RESTART if !self.ready => {
                        self.ready = true;
                        t.ready = Some(self.mpv.get_f64("duration").unwrap_or(0.0));
                    }
                    mpv::EVENT_END_FILE => {
                        if let Some((mpv::END_FILE_REASON_ERROR, code)) = end {
                            t.error = Some(format!("не удалось открыть видео: {}", self.mpv.error(code)));
                        }
                    }
                    mpv::EVENT_SHUTDOWN => t.error = Some("проигрыватель завершился".into()),
                    _ => {}
                }
            }
            if self.ready {
                t.pos = self.mpv.get_f64("time-pos").unwrap_or(0.0);
                t.dur = self.mpv.get_f64("duration").unwrap_or(0.0);
                t.playing = self.mpv.get_flag("pause") == Some(false);
                t.eof = self.mpv.get_flag("eof-reached") == Some(true);
            }
            t
        }

        fn play(&mut self) {
            let _ = self.mpv.set("pause", "no");
        }

        fn pause(&mut self) {
            let _ = self.mpv.set("pause", "yes");
        }

        fn toggle(&mut self) {
            let _ = self.mpv.command(&["cycle", "pause"]);
        }

        fn seek(&mut self, secs: f64, relative: bool) {
            let _ = self.mpv.command(&["seek", &format!("{secs:.3}"), if relative { "relative" } else { "absolute" }]);
        }

        fn set_cursor(&mut self, on: bool) {
            // mpv сам показывает курсор при движении и прячет через 3 с покоя.
            let _ = self.mpv.set("cursor-autohide", if on { "3000" } else { "always" });
        }

        fn rearm(&mut self, at: f64) {
            // keep-open: mpv стоит на последнем кадре; перемотка в начало сбрасывает «конец файла».
            // `exact` — точно на этот момент, а не на ближайший опорный кадр.
            let _ = self.mpv.set("pause", "yes");
            let _ = self.mpv.command(&["seek", &format!("{at:.3}"), "absolute+exact"]);
        }

        fn set_muted(&mut self, muted: bool) -> Result<bool, String> {
            self.mpv.set("mute", if muted { "yes" } else { "no" })?;
            self.mpv
                .get_flag("mute")
                .ok_or_else(|| "libmpv не подтвердил состояние mute".to_string())
        }

        fn audio_debug(&self) -> String {
            let mute = self
                .mpv
                .get_flag("mute")
                .map_or("?", |mute| if mute { "yes" } else { "no" });
            let volume = self
                .mpv
                .get_f64("volume")
                .map_or_else(|| "?".into(), |volume| format!("{volume:.0}"));
            let aid = self
                .mpv
                .get_f64("aid")
                .map_or_else(|| "no/unknown".into(), |aid| format!("{aid:.0}"));
            let params = self
                .mpv
                .get_string("audio-params")
                .unwrap_or_else(|| "unknown".into());
            let device = self
                .mpv
                .get_string("audio-device")
                .unwrap_or_else(|| "unknown".into());
            format!(
                "engine=libmpv mute={mute} volume={volume} aid={aid} params={params} device={device}"
            )
        }

        fn is_playing(&self) -> Option<bool> {
            self.mpv.get_flag("pause").map(|paused| !paused)
        }

    }

    // ------------------------------------------------------------ MFPlay (запасной)

    struct MfEngine {
        player: IMFPMediaPlayer,
        ready: bool,
        duration: Option<f64>,
        /// Когда нажали «старт».
        started: Option<std::time::Instant>,
        /// Видео действительно пошло (MFPlay был в состоянии «играет»).
        played: bool,
        /// Ошибка начальной установки звука; не мешает показу, но видна в журнале.
        initial_mute_error: Option<String>,
    }

    fn secs(p: windows::core::Result<PROPVARIANT>) -> f64 {
        p.ok().and_then(|v| i64::try_from(&v).ok()).map_or(0.0, |t| t as f64 / 1e7)
    }

    fn stable_duration(last: &mut Option<f64>, sample: f64) -> f64 {
        if sample.is_finite() && sample > 0.0 {
            *last = Some(sample);
        }
        last.unwrap_or(sample)
    }

    impl MfEngine {
        unsafe fn new(hwnd: HWND, src: &Path, muted: bool) -> windows::core::Result<MfEngine> {
            let mut player: Option<IMFPMediaPlayer> = None;
            MFPCreateMediaPlayer(PCWSTR::null(), BOOL::from(false), MFP_OPTION_NONE, None, hwnd, Some(&mut player))?;
            let player = player.ok_or_else(windows::core::Error::empty)?;
            let mut item: Option<IMFPMediaItem> = None;
            player.CreateMediaItemFromURL(&HSTRING::from(src.as_os_str()), BOOL::from(true), 0, Some(&mut item))?;
            player.SetMediaItem(&item.ok_or_else(windows::core::Error::empty)?)?;
            // MFPlay по умолчанию не заглушён, но явно приводим состояние к
            // запрошенному: новый runtime Agent всегда начинает со звуком.
            let initial_mute_error = player
                .SetMute(BOOL::from(muted))
                .err()
                .map(|error| format!("MFPlay начальный SetMute: {error}"));
            Ok(MfEngine {
                player,
                ready: false,
                duration: None,
                started: None,
                played: false,
                initial_mute_error,
            })
        }
    }

    impl Drop for MfEngine {
        fn drop(&mut self) {
            unsafe {
                let _ = self.player.Shutdown();
            }
        }
    }

    impl Engine for MfEngine {
        fn tick(&mut self) -> Tick {
            let mut t = Tick::default();
            unsafe {
                let state = self.player.GetState().unwrap_or(MFP_MEDIAPLAYER_STATE_EMPTY);
                let dur = stable_duration(&mut self.duration, secs(self.player.GetDuration(&MFP_POSITIONTYPE_100NS)));
                t.dur = dur;
                if !self.ready {
                    if state == MFP_MEDIAPLAYER_STATE_STOPPED {
                        // Файл открыт. Пауза выводит первый кадр и готовит воспроизведение.
                        let _ = self.player.Pause();
                        self.ready = true;
                        t.ready = Some(dur);
                    }
                    return t;
                }
                t.pos = secs(self.player.GetPosition(&MFP_POSITIONTYPE_100NS));
                t.dur = dur;
                t.playing = state == MFP_MEDIAPLAYER_STATE_PLAYING;
                self.played |= t.playing;
                // В конце файла MFPlay сам переходит в «остановлено». Сразу после Play() он тоже ещё
                // «остановлен» — поэтому конец засчитываем, только если видео уже успело поиграть.
                t.eof = self.played && state == MFP_MEDIAPLAYER_STATE_STOPPED;
                if self.started.is_some_and(|s| !self.played && s.elapsed() > std::time::Duration::from_secs(8)) {
                    t.error = Some("Windows не смог воспроизвести это видео".into());
                }
            }
            t
        }

        fn play(&mut self) {
            self.started = Some(std::time::Instant::now());
            unsafe {
                let _ = self.player.Play();
            }
        }

        fn pause(&mut self) {
            unsafe {
                let _ = self.player.Pause();
            }
        }

        fn toggle(&mut self) {
            unsafe {
                if self.player.GetState().ok() == Some(MFP_MEDIAPLAYER_STATE_PLAYING) {
                    let _ = self.player.Pause();
                } else {
                    let _ = self.player.Play();
                }
            }
        }

        fn seek(&mut self, d: f64, relative: bool) {
            unsafe {
                let dur = secs(self.player.GetDuration(&MFP_POSITIONTYPE_100NS));
                let base = if relative { secs(self.player.GetPosition(&MFP_POSITIONTYPE_100NS)) } else { 0.0 };
                let to = (base + d).clamp(0.0, (dur - 0.5).max(0.0));
                let _ = self.player.SetPosition(&MFP_POSITIONTYPE_100NS, &PROPVARIANT::from((to * 1e7) as i64));
            }
        }

        fn rearm(&mut self, at: f64) {
            // В конце MFPlay «остановлен»: в начало и пауза (выводит первый кадр). Конец снова
            // засчитаем, только когда видео опять поиграет.
            self.played = false;
            self.started = None;
            unsafe {
                let _ = self.player.SetPosition(&MFP_POSITIONTYPE_100NS, &PROPVARIANT::from((at * 1e7) as i64));
                let _ = self.player.Pause();
            }
        }

        fn set_muted(&mut self, muted: bool) -> Result<bool, String> {
            unsafe {
                self.player
                    .SetMute(windows::Win32::Foundation::BOOL::from(muted))
                    .map_err(|error| format!("MFPlay SetMute: {error}"))?;
                self.player
                    .GetMute()
                    .map(|value| value.as_bool())
                    .map_err(|error| format!("MFPlay GetMute: {error}"))
            }
        }

        fn audio_debug(&self) -> String {
            let mute = unsafe {
                self.player
                    .GetMute()
                    .map_or("?", |value| if value.as_bool() { "yes" } else { "no" })
            };
            format!(
                "engine=mfplay mute={mute} initial_mute_error={}",
                self.initial_mute_error.as_deref().unwrap_or("none")
            )
        }

        fn is_playing(&self) -> Option<bool> {
            unsafe {
                self.player
                    .GetState()
                    .ok()
                    .map(|state| state == MFP_MEDIAPLAYER_STATE_PLAYING)
            }
        }
    }

    // ------------------------------------------------------------ окно и цикл

    /// Видео живёт в обычном слое окон: «поверх всех» со встроенным движком ненадёжен.
    unsafe fn raise_video_window(hwnd: HWND) {
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
        if let Err(error) = SetWindowPos(hwnd, HWND_TOP, 0, 0, 0, 0, flags) {
            eprintln!("VIDEO Z-ORDER: cannot raise active video: {error}");
        }
        let _ = keep_stage_below_video(HWND(crate::engines::powerpoint::own_stage_window() as *mut _), hwnd);
    }

    /// Чиним только перевёрнутую пару, сами сцену выше видео не поднимаем.
    /// Возвращает true только если SetWindowPos действительно изменил порядок.
    unsafe fn keep_stage_below_video(stage: HWND, video: HWND) -> bool {
        if stage.is_invalid()
            || video.is_invalid()
            || !IsWindow(stage).as_bool()
            || !IsWindow(video).as_bool()
        {
            return false;
        }
        let mut above = GetWindow(video, GW_HWNDPREV).unwrap_or_default();
        // Обход ограничен: другой процесс может менять порядок окон одновременно с нами.
        for _ in 0..4096 {
            if above.is_invalid() {
                return false;
            }
            if above == stage {
                return match SetWindowPos(
                    stage,
                    video,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE
                ) {
                    Ok(()) => true,
                    Err(error) => {
                        eprintln!("VIDEO Z-ORDER: cannot place stage below video: {error}");
                        false
                    }
                };
            }
            above = GetWindow(above, GW_HWNDPREV).unwrap_or_default();
        }
        false
    }

    #[cfg(test)]
    mod layer_tests {
        use super::*;

        #[test]
        fn mfplay_duration_does_not_regress_to_unknown() {
            let mut known = None;
            assert_eq!(stable_duration(&mut known, 2.417), 2.417);
            assert_eq!(stable_duration(&mut known, 0.0), 2.417);
            assert_eq!(stable_duration(&mut known, f64::NAN), 2.417);
            assert_eq!(stable_duration(&mut known, 2.5), 2.5);
        }

        #[test]
        fn stage_policy_uses_live_window_in_every_video_state() {
            use crate::fleet::protocol::VideoPhase;
            for state in [
                VideoPhase::Preparing,
                VideoPhase::Ready,
                VideoPhase::Playing,
                VideoPhase::Paused,
                VideoPhase::Stopped,
                VideoPhase::Ended,
                VideoPhase::Closing
            ] {
                assert!(
                    !super::super::stage_on_top_with(true, Some(77), |_| true),
                    "живое окно выше фона в состоянии {state:?}"
                );
            }
            assert!(super::super::stage_on_top_with(true, None, |_| true));
            assert!(
                super::super::stage_on_top_with(true, Some(77), |_| false),
                "устаревший HWND не удерживает фон"
            );
            assert!(!super::super::stage_on_top_with(false, None, |_| true));
        }

        #[test]
        fn stale_window_cannot_mask_current_or_closing_window() {
            assert_eq!(
                super::super::first_valid_window([71, 72, 73], |hwnd| hwnd != 71),
                Some(72)
            );
            assert_eq!(super::super::first_valid_window([71, 72], |_| false), None);
            assert_eq!(super::super::first_valid_window([0, 73], |_| true), Some(73));
        }

        struct TestWindow(HWND);
        impl Drop for TestWindow {
            fn drop(&mut self) {
                unsafe { let _ = DestroyWindow(self.0); }
            }
        }

        unsafe fn dump_chain(label: &str, start: HWND) {
            let mut current = start;
            for index in 0..16 {
                if current.is_invalid() {
                    break;
                }
                let mut class = [0u16; 64];
                let len = GetClassNameW(current, &mut class);
                let topmost = GetWindowLongW(current, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0;
                eprintln!(
                    "O75 {label}[{index}]={current:?} class={} topmost={topmost}",
                    String::from_utf16_lossy(&class[..len as usize]),
                );
                current = GetWindow(current, GW_HWNDPREV).unwrap_or_default();
            }
        }

        // IME and tooltip windows may legally appear between the video and the stage.
        unsafe fn assert_above(above: HWND, below: HWND) {
            let mut current = GetWindow(below, GW_HWNDPREV).unwrap_or_default();
            for _ in 0..4096 {
                if current.is_invalid() {
                    dump_chain("video and above", above);
                    dump_chain("stage and above", below);
                    panic!("expected {above:?} above {below:?}");
                }
                if current == above {
                    return;
                }
                current = GetWindow(current, GW_HWNDPREV).unwrap_or_default();
            }
            panic!("window chain is too long while checking {above:?} above {below:?}");
        }

        #[test]
        #[ignore = "requires Windows interactive session and PRESENTATOR_STAGE12_NATIVE=I_UNDERSTAND"]
        fn stage18_native_video_stays_above_stage_and_loop_spare() {
            assert_eq!(std::env::var("PRESENTATOR_STAGE12_NATIVE").ok().as_deref(),
                Some("I_UNDERSTAND"));
            unsafe {
                let rect = Some((-3500, -3500, 160, 90));
                let stage = TestWindow(create_window(false, false, rect, None).unwrap());
                let first = TestWindow(create_window(false, false, rect, None).unwrap());
                let spare = TestWindow(create_window(false, false, rect, None).unwrap());
                let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
                SetWindowPos(first.0, HWND_TOP, 0, 0, 0, 0, flags).unwrap();
                SetWindowPos(stage.0, HWND_TOPMOST, 0, 0, 0, 0, flags).unwrap();
                assert!(keep_stage_below_video(stage.0, first.0));
                assert_above(first.0, stage.0);
                assert_eq!(GetWindowLongW(stage.0, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0, 0);

                // Delayed GUI activation covers the video again.
                SetWindowPos(stage.0, HWND_TOP, 0, 0, 0, 0, flags).unwrap();
                assert!(keep_stage_below_video(stage.0, first.0));
                assert_above(first.0, stage.0);

                // Loop switches to the prepared player; the old window goes down.
                SetWindowPos(spare.0, HWND_TOP, 0, 0, 0, 0, flags).unwrap();
                SetWindowPos(first.0, HWND_BOTTOM, 0, 0, 0, 0, flags).unwrap();
                SetWindowPos(stage.0, HWND_TOP, 0, 0, 0, 0, flags).unwrap();
                for index in 0..20 {
                    let repaired = keep_stage_below_video(stage.0, spare.0);
                    assert_above(spare.0, stage.0);
                    assert_eq!(repaired, index == 0, "правильный порядок не требует SetWindowPos");
                }
                // Close: после исчезновения окна фон снова может стать TopMost.
                SetWindowPos(spare.0, HWND_BOTTOM, 0, 0, 0, 0, flags).unwrap();
                SetWindowPos(stage.0, HWND_TOPMOST, 0, 0, 0, 0, flags).unwrap();
                assert_ne!(GetWindowLongW(stage.0, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0, 0);
            }
        }
    }

    pub fn wake(thread: u32) {
        unsafe {
            let _ = PostThreadMessageW(thread, WM_APP, WPARAM(0), LPARAM(0));
        }
    }

    /// Окно операторского видео. Оно не участвует в паре «сцена — показ» и
    /// ведёт себя как обычное оконное приложение.
    static OPERATOR_VIDEO_HWND: AtomicIsize = AtomicIsize::new(0);
    const WM_VIDEO_SPACE: u32 = WM_APP + 0x51;
    const WM_VIDEO_SEEK: u32 = WM_APP + 0x52;
    const VK_LEFT: usize = 0x25;
    const VK_RIGHT: usize = 0x27;

    unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        let operator = OPERATOR_VIDEO_HWND.load(Ordering::SeqCst) == hwnd.0 as isize;
        match msg {
            // Одно физическое нажатие; autorepeat Windows (бит 30 lParam) и
            // key-up игнорируются. Состояние плеера здесь не меняется.
            WM_KEYDOWN
                if operator
                    && w.0 == 0x20
                    && (l.0 & (1 << 30)) == 0 =>
            {
                let _ = PostThreadMessageW(
                    GetCurrentThreadId(),
                    WM_VIDEO_SPACE,
                    WPARAM(0),
                    LPARAM(0),
                );
                LRESULT(0)
            }
            WM_KEYDOWN
                if operator
                    && matches!(w.0, VK_LEFT | VK_RIGHT)
                    && (l.0 & (1 << 30)) == 0 =>
            {
                let delta = if w.0 == VK_LEFT { -10 } else { 10 };
                let _ = PostThreadMessageW(
                    GetCurrentThreadId(),
                    WM_VIDEO_SEEK,
                    WPARAM(delta as isize as usize),
                    LPARAM(0),
                );
                LRESULT(0)
            }
            // В показе курсор над видео не показываем; в операторском окне
            // курсор обычный, чтобы окном можно было пользоваться.
            WM_SETCURSOR if !operator => {
                if super::SHOW_CURSOR.load(std::sync::atomic::Ordering::SeqCst) {
                    SetCursor(LoadCursorW(None, IDC_ARROW).unwrap_or_default());
                } else {
                    SetCursor(None);
                }
                LRESULT(1)
            }
            WM_SETCURSOR => {
                SetCursor(LoadCursorW(None, IDC_ARROW).unwrap_or_default());
                LRESULT(1)
            }
            // Окно показа не забирает фокус у сцены даже по щелчку.
            WM_MOUSEACTIVATE if !operator => LRESULT(MA_NOACTIVATE as isize),
            WM_CLOSE if operator => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_DESTROY if operator => {
                let _ = OPERATOR_VIDEO_HWND.compare_exchange(
                    hwnd.0 as isize,
                    0,
                    Ordering::SeqCst,
                    Ordering::SeqCst,
                );
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, w, l),
        }
    }

    pub(super) unsafe fn own_window_valid(hwnd: isize) -> bool {
        if hwnd == 0 {
            return false;
        }
        let hwnd = HWND(hwnd as *mut _);
        if !IsWindow(hwnd).as_bool() {
            return false;
        }
        let mut owner = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut owner));
        if owner != std::process::id() {
            return false;
        }
        let mut class = [0u16; 64];
        let len = GetClassNameW(hwnd, &mut class);
        len > 0 && String::from_utf16_lossy(&class[..len as usize]) == "PresentatorVideo"
    }

    unsafe fn create_window(operator: bool, windowed: bool, rect: Option<(i32, i32, i32, i32)>, embedded_parent: Option<isize>) -> windows::core::Result<HWND> {
        let hinst: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = w!("PresentatorVideo");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: hinst,
            lpszClassName: class,
            hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassW(&wc); // повторная регистрация вернёт ошибку — это нормально
        if let Some(parent) = embedded_parent.filter(|parent| *parent != 0) {
            let (x, y, cx, cy) = rect.unwrap_or((0, 0, 1, 1));
            let hwnd = CreateWindowExW(
                WS_EX_NOACTIVATE,
                class,
                w!(""),
                WS_CHILD | WS_CLIPSIBLINGS | WS_CLIPCHILDREN,
                x,
                y,
                cx.max(1),
                cy.max(1),
                HWND(parent as *mut _),
                None,
                hinst,
                None,
            )?;
            OPERATOR_VIDEO_HWND.store(hwnd.0 as isize, Ordering::SeqCst);
            return Ok(hwnd);
        }
        if operator {
            let (x, y, cx, cy) = rect.unwrap_or((120, 120, 960, 540));
            let hwnd = CreateWindowExW(
                WS_EX_APPWINDOW,
                class,
                w!("Presentator — видео оператора"),
                WS_OVERLAPPEDWINDOW,
                x,
                y,
                cx,
                cy,
                None,
                None,
                hinst,
                None,
            )?;
            OPERATOR_VIDEO_HWND.store(hwnd.0 as isize, Ordering::SeqCst);
            return Ok(hwnd);
        }
        let (x, y, cx, cy) = match (windowed, rect) {
            (true, _) => (120, 120, 960, 540),
            (false, Some(r)) => r,
            (false, None) => (0, 0, GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)),
        };
        CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, class, w!("Presentator — видео"), WS_POPUP, x, y, cx, cy, None, None, hinst, None)
    }

    /// Окно видео со своим движком.
    struct Player {
        hwnd: HWND,
        engine: Box<dyn Engine>,
        ready: bool,
    }

    impl Drop for Player {
        fn drop(&mut self) {
            unsafe {
                // Сначала движок (он рисует в окно), потом окно.
                let e = std::mem::replace(&mut self.engine, Box::new(NoEngine));
                drop(e);
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }

    /// Пустышка на время разборки `Player`.
    struct NoEngine;

    impl Engine for NoEngine {
        fn tick(&mut self) -> Tick {
            Tick::default()
        }
        fn play(&mut self) {}
        fn pause(&mut self) {}
        fn toggle(&mut self) {}
        fn seek(&mut self, _: f64, _: bool) {}
        fn rearm(&mut self, _: f64) {}
        fn set_muted(&mut self, _: bool) -> Result<bool, String> { Ok(false) }
        fn is_playing(&self) -> Option<bool> { None }
    }

    const OPEN_CANCELLED: &str = "video open cancelled";

    /// Окно (видно, но под сценой) и движок: libmpv, если не вышло — MFPlay.
    unsafe fn open_player(src: &Path, operator: bool, windowed: bool, rect: Option<(i32, i32, i32, i32)>, embedded_parent: Option<isize>, cancel: &AtomicBool, muted: bool) -> Result<Player, String> {
        if cancel.load(Ordering::SeqCst) {
            return Err(OPEN_CANCELLED.into());
        }
        let hwnd = create_window(operator, windowed, rect, embedded_parent).map_err(|e| e.message().to_string())?;
        if cancel.load(Ordering::SeqCst) {
            let _ = DestroyWindow(hwnd);
            return Err(OPEN_CANCELLED.into());
        }
        if operator {
            // Оконное приложение создаётся скрытым: видимость применит
            // Ready/SetVisible, поэтому намеренно скрытый материал не
            // мелькает до первого кадра.
            let _ = ShowWindow(hwnd, SW_HIDE);
        } else {
            // Окно видно, но лежит под сценой (она поверх всех окон): в него уже выводится первый кадр.
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            // Явно в самый низ: новое окно иначе встаёт выше обычных окон, и если сцена вдруг
            // не «поверх всех», зритель увидел бы первый кадр до «Старт».
            let _ = SetWindowPos(hwnd, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
        let engine: Result<Box<dyn Engine>, String> = match MpvEngine::new(hwnd, src, muted) {
            Ok(e) => Ok(Box::new(e)),
            // libmpv недоступен — играем движком Windows.
            Err(mpv_err) => {
                crate::jlog!("[Video] libmpv недоступен, используется MFPlay: {mpv_err}");
                MfEngine::new(hwnd, src, muted)
                    .map(|e| Box::new(e) as Box<dyn Engine>)
                    .map_err(|e| format!("{mpv_err}; Media Foundation: {}", e.message()))
            }
        };
        match engine {
            Ok(engine) if cancel.load(Ordering::SeqCst) => {
                drop(engine);
                let _ = DestroyWindow(hwnd);
                Err(OPEN_CANCELLED.into())
            }
            Ok(engine) => Ok(Player { hwnd, engine, ready: false }),
            Err(e) => {
                let _ = DestroyWindow(hwnd);
                Err(e)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    #[allow(clippy::too_many_arguments)]
    pub fn run(src: &Path, windowed: bool, operator: bool, rect: Option<(i32, i32, i32, i32)>, embedded_parent: Option<isize>, rx: Receiver<VCmd>, id_tx: Sender<u32>, cancel: Arc<AtomicBool>, muted: bool, on_event: impl Fn(VideoEvent)) {
        unsafe {
            // Очередь сообщений потока должна существовать до того, как в неё начнут писать.
            let mut msg = MSG::default();
            let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
            let _ = id_tx.send(GetCurrentThreadId());
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let opened = if cancel.load(Ordering::SeqCst) {
                Err(OPEN_CANCELLED.into())
            } else {
                open_player(src, operator, windowed, rect, embedded_parent, &cancel, muted)
            };
            match opened {
                Ok(main) if !cancel.load(Ordering::SeqCst) => {
                    on_event(VideoEvent::Window(main.hwnd.0 as isize));
                    event_loop(
                        main,
                        operator,
                        embedded_parent.is_some(),
                        muted,
                        &|| open_player(src, operator, windowed, rect, embedded_parent, &cancel, muted),
                        &rx,
                        &on_event,
                    )
                }
                Ok(_) => {}
                Err(e) if e == OPEN_CANCELLED => {}
                Err(e) => on_event(VideoEvent::Error(e)),
            }
            CoUninitialize();
            // Подтверждение после уничтожения Player/окна/движка и CoUninitialize.
            on_event(VideoEvent::Closed);
        }
    }

    /// Повтор по кругу без перемотки на стыке. Перемотка в начало (как `loop-file` у mpv) на миг
    /// оставляет окно без кадра — на экране мелькал чёрный (найдено 14.10.2026). Поэтому, пока
    /// включён повтор, рядом держится второй проигрыватель того же файла: загружен, в начале, на
    /// паузе, окно под сценой. Доиграл первый (его последний кадр ещё на экране) — второй выходит
    /// наверх и сразу играет, а первый уходит вниз и перематывается: к следующему кругу роли меняются.
    unsafe fn event_loop(mut main: Player, operator: bool, embedded: bool, initial_muted: bool, open_spare: &dyn Fn() -> Result<Player, String>, rx: &Receiver<VCmd>, on_event: &impl Fn(VideoEvent)) {
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        let timer = SetTimer(None, 0, TICK_MS, None);
        let mut stage_hwnd = HWND::default();
        let mut visible = !embedded;
        let (mut started, mut repeat) = (false, false);
        let mut muted = initial_muted;
        // Явно подтверждаем стартовое состояние звука до первого кадра.
        match main.engine.set_muted(muted) {
            Ok(confirmed) => on_event(VideoEvent::Mute {
                desired: muted,
                confirmed: Some(confirmed),
                error: None,
            }),
            Err(error) => on_event(VideoEvent::Mute {
                desired: muted,
                confirmed: None,
                error: Some(error),
            }),
        }
        let mut stop_pending = false;
        let mut restart_pending = false;
        // Режим курсора — как выбран сейчас; меняется на лету (проверяем на
        // каждом такте). В операторском окне курсор всегда обычный.
        let mut cursor = if operator { true } else { SHOW_CURSOR.load(Ordering::SeqCst) };
        main.engine.set_cursor(cursor);
        let mut spare: Option<Player> = None;
        let mut last_pos: Option<(u32, u32, bool)> = None;
        let mut ticks = 0u32;
        let mut msg = MSG::default();
        'outer: while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.hwnd.is_invalid() && msg.message == WM_VIDEO_SPACE {
                on_event(VideoEvent::KeySpace);
                continue;
            }
            if msg.hwnd.is_invalid() && msg.message == WM_VIDEO_SEEK {
                on_event(VideoEvent::KeySeek(msg.wParam.0 as i32));
                continue;
            }
            if msg.hwnd.is_invalid() && msg.message == WM_APP {
                while let Ok(c) = rx.try_recv() {
                    match c {
                        VCmd::Quit => break 'outer,
                        VCmd::Repeat(on) => {
                            repeat = on;
                            if !on {
                                spare = None; // второй проигрыватель больше не нужен
                            }
                        }
                        VCmd::Start if main.ready && !started => {
                            started = true;
                            if !operator { raise_video_window(main.hwnd); }
                            main.engine.play();
                        }
                        VCmd::Pause if main.ready && started => {
                            if main.engine.is_playing() != Some(false) {
                                main.engine.pause();
                            }
                        }
                        VCmd::Resume if main.ready => {
                            started = true;
                            if !operator { raise_video_window(main.hwnd); }
                            main.engine.play();
                        }
                        VCmd::Stop => {
                            restart_pending = false;
                            if main.ready {
                                started = false;
                                stop_pending = false;
                                main.engine.rearm(0.0);
                                last_pos = None;
                                on_event(VideoEvent::Stopped);
                            } else {
                                stop_pending = true;
                            }
                        }
                        VCmd::Restart => {
                            stop_pending = false;
                            if main.ready {
                                restart_pending = false;
                                started = true;
                                main.engine.rearm(0.0);
                                if !operator { raise_video_window(main.hwnd); }
                                main.engine.play();
                                last_pos = None;
                            } else {
                                restart_pending = true;
                            }
                        }
                        VCmd::SetMuted(value) => {
                            muted = value;
                            let mut error = None;
                            let mut confirmed = None;
                            match main.engine.set_muted(value) {
                                Ok(actual) => confirmed = Some(actual),
                                Err(reason) => error = Some(reason),
                            }
                            crate::jlog!(
                                "[Video] SET_MUTED desired={value} confirmed={confirmed:?} error={error:?}"
                            );
                            if let Some(sp) = spare.as_mut() {
                                if let Err(reason) = sp.engine.set_muted(value) {
                                    error.get_or_insert(reason);
                                }
                            }
                            on_event(VideoEvent::Mute {
                                desired: value,
                                confirmed,
                                error,
                            });
                        }
                        VCmd::Raise if main.ready => {
                            if !operator {
                                raise_video_window(main.hwnd);
                            }
                        }
                        VCmd::SetVisible(value) if operator => {
                            visible = value;
                            if main.ready {
                                if value {
                                    let _ = ShowWindow(main.hwnd, SW_SHOW);
                                } else {
                                    let _ = ShowWindow(main.hwnd, SW_HIDE);
                                }
                            }
                        }
                        VCmd::SetRect(x, y, width, height) if embedded || !operator => {
                            let _ = SetWindowPos(
                                main.hwnd,
                                HWND_TOP,
                                x,
                                y,
                                width.max(1),
                                height.max(1),
                                SWP_NOACTIVATE,
                            );
                            if let Some(spare) = spare.as_mut() {
                                let _ = SetWindowPos(
                                    spare.hwnd,
                                    HWND_TOP,
                                    x,
                                    y,
                                    width.max(1),
                                    height.max(1),
                                    SWP_NOACTIVATE,
                                );
                            }
                        }
                        VCmd::Toggle if started => main.engine.toggle(),
                        VCmd::Seek(d) if main.ready => main.engine.seek(d, true),
                        VCmd::SeekTo(d) if main.ready => main.engine.seek(d, false),
                        _ => {}
                    }
                }
                continue;
            }
            if msg.hwnd.is_invalid() && msg.message == WM_TIMER && msg.wParam.0 == timer {
                ticks += 1;
                if main.ready && !operator {
                    if stage_hwnd.is_invalid() || !IsWindow(stage_hwnd).as_bool() {
                        stage_hwnd = HWND(crate::engines::powerpoint::own_stage_window() as *mut _);
                    }
                    // Готовый, playing, paused, stopped и ended проигрыватель
                    // владеет одной и той же парой окон до уничтожения HWND.
                    let _ = keep_stage_below_video(stage_hwnd, main.hwnd);
                }
                let c = if operator { true } else { SHOW_CURSOR.load(Ordering::SeqCst) };
                if c != cursor {
                    cursor = c;
                    main.engine.set_cursor(c);
                    if let Some(sp) = spare.as_mut() {
                        sp.engine.set_cursor(c);
                    }
                }
                // Второй проигрыватель — как только основной загружен (вдвоём грузиться дольше).
                if repeat && main.ready && spare.is_none() {
                    spare = open_spare().ok();
                    if let Some(sp) = spare.as_mut() {
                        sp.engine.set_cursor(cursor);
                        let _ = sp.engine.set_muted(muted);
                    }
                }
                if let Some(sp) = spare.as_mut() {
                    let st = sp.engine.tick();
                    if st.error.is_some() {
                        spare = None; // не вышло — повтор будет перемоткой, как раньше
                    } else if st.ready.is_some() {
                        sp.ready = true;
                        sp.engine.rearm(LOOP_START);
                    }
                }
                let t = main.engine.tick();
                if let Some(e) = t.error {
                    on_event(VideoEvent::Error(e));
                    break;
                }
                if let Some(dur) = t.ready {
                    if !main.ready {
                        main.ready = true;
                        if !operator {
                            raise_video_window(main.hwnd);
                        } else if visible {
                            let _ = ShowWindow(main.hwnd, SW_SHOW);
                        } else {
                            let _ = ShowWindow(main.hwnd, SW_HIDE);
                        }
                        crate::jlog!("[Video] READY {}", main.engine.audio_debug());
                        on_event(VideoEvent::Ready(dur));
                        if stop_pending {
                            stop_pending = false;
                            started = false;
                            main.engine.rearm(0.0);
                            last_pos = None;
                            on_event(VideoEvent::Stopped);
                        } else if restart_pending {
                            restart_pending = false;
                            started = true;
                            main.engine.rearm(0.0);
                            if !operator { raise_video_window(main.hwnd); }
                            main.engine.play();
                            last_pos = None;
                        }
                    }
                }
                if !main.ready {
                    if ticks > OPEN_TIMEOUT_TICKS {
                        on_event(VideoEvent::Error("не удалось открыть видео".into()));
                        break;
                    }
                    continue;
                }

                // Сообщаем только об изменениях: иначе GUI 10 раз в секунду перерисовывал бы окна впустую.
                // На стыке повтора «остановилось в конце» оператору не показываем.
                let now = (t.pos as u32, t.dur as u32, t.playing);
                if last_pos != Some(now) && !(started && t.eof && repeat) {
                    last_pos = Some(now);
                    on_event(VideoEvent::Pos { pos: t.pos, dur: t.dur, playing: t.playing });
                }
                if !(started && t.eof) {
                    continue;
                }
                if repeat {
                    match spare.take().filter(|sp| sp.ready) {
                        // Второй — наверх и играть; первый — вниз, в начало, на паузу: он следующий.
                        Some(mut next) => {
                            if !operator { raise_video_window(next.hwnd); }
                            next.engine.play();
                            let _ = SetWindowPos(main.hwnd, HWND_BOTTOM, 0, 0, 0, 0, flags);
                            main.engine.rearm(LOOP_START);
                            std::mem::swap(&mut main, &mut next);
                            spare = Some(next);
                            on_event(VideoEvent::Window(main.hwnd.0 as isize));
                        }
                        // Второй ещё не готов — перемотка в том же окне.
                        None => {
                            main.engine.rearm(LOOP_START);
                            main.engine.play();
                        }
                    }
                    last_pos = None;
                } else {
                    // Подготовленный первый кадр остаётся над сценой до запуска или закрытия.
                    started = false;
                    main.engine.rearm(0.0);
                    last_pos = None;
                    on_event(VideoEvent::Ended);
                }
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let _ = KillTimer(None, timer);
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// Повтор по кругу без экрана: окно за пределами монитора, события и журнал mpv.
    /// TEST_VIDEO=ролик.mp4 PRESENTATOR_MPV_LOG=mpv.log cargo test --release video::tests::loop_offscreen -- --exact --ignored --nocapture
    #[test]
    #[ignore]
    fn loop_offscreen() {
        let src = std::path::PathBuf::from(std::env::var("TEST_VIDEO").unwrap());
        let secs: u64 = std::env::var("TEST_SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(12);
        let (tx, rx) = channel();
        let t0 = Instant::now();
        // TEST_ONSCREEN=1 — окно на экране (снимающий скрипт делает его прозрачным для глаза и мыши).
        let rect = if std::env::var("TEST_ONSCREEN").is_ok() { (200, 200, 960, 540) } else { (-4000, 0, 960, 540) };
        let repeat = std::env::var("TEST_NO_REPEAT").is_err();
        let v = Video::start(&src, false, Some(rect), repeat, move |ev| {
            let _ = tx.send(ev);
        });
        let mut started = false;
        while t0.elapsed() < Duration::from_secs(secs) {
            match rx.recv_timeout(Duration::from_millis(200)) {
                Ok(VideoEvent::Ready(d)) => {
                    println!("{:>6} ms ready dur={d:.2}", t0.elapsed().as_millis());
                    if !started {
                        v.play();
                        started = true;
                    }
                }
                Ok(VideoEvent::Pos { pos, dur, playing }) => println!("{:>6} ms pos={pos:.2}/{dur:.2} playing={playing}", t0.elapsed().as_millis()),
                Ok(VideoEvent::Ended) => println!("{:>6} ms ENDED", t0.elapsed().as_millis()),
                Ok(VideoEvent::Error(e)) => panic!("{e}"),
                Ok(_) => {}
                Err(_) => {}
            }
        }
    }
}

#[cfg(test)]
#[path = "video_flow_tests.rs"]
mod flow_tests;

#[cfg(all(test, windows))]
#[path = "video_stage12_native_tests.rs"]
mod stage12_native_tests;
