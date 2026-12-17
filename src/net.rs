//! Сетевой слой: типизированный протокол поверх WebSocket, сервер и клиент.
//! С интерфейсом общается только через каналы — никаких вызовов GUI из сетевых потоков.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc as tmpsc, oneshot, watch};
use tokio_tungstenite::tungstenite::Message;

use crate::health::HealthInfo;

pub const CHUNK: usize = 256 * 1024;

/// Команды управления. Одинаковы для локального управления и для сети.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "c")]
pub enum Cmd {
    Open { id: u64 },
    Next,
    Prev,
    GoTo { page: usize },
    Close,
    Remove { id: u64 },
    Move { id: u64, up: bool },
    Clear,
    /// Закрыть показ (если есть) и вывести на сервере сцену с фоном.
    Background,
    /// Пробел или «Старт»: видео — запуск, затем пауза/продолжить; презентация — следующий шаг.
    Play,
    /// Закрыть показ и вывести на сервере экран часов.
    Clock,
    /// Закрыть показ и вывести на сервере экран таймера.
    Timer,
    /// Режим таймера (обратный отсчёт на `secs` секунд или секундомер).
    TimerSet { countdown: bool, secs: u32 },
    /// Запустить или остановить таймер.
    TimerRun { run: bool },
    /// Таймер — на начало (и остановить).
    TimerReset,
    /// Вернуть стандартный фон сцены (выбранный удаляется).
    BackgroundReset,
    /// Плеер: играть трек (музыка; вставка, если играла, прекращается).
    AudioPlay { id: u64 },
    /// Плеер: сыграть трек один раз «вставкой» — музыка на это время на паузе, потом продолжается.
    AudioInsert { id: u64 },
    /// Плеер: оборвать вставку сразу — музыка продолжается с того же места.
    AudioEndInsert,
    /// Плеер: пауза / продолжить; если ничего не играет — старт.
    AudioToggle,
    /// Плеер: стоп с плавным затуханием; повторный «Стоп» во время затухания — сразу.
    AudioStop,
    AudioNext,
    AudioPrev,
    /// Перемотка того, что сейчас звучит, на `secs` секунд от начала.
    AudioSeek { secs: u32 },
    /// Режим: `list` — играть по списку (в конце — сначала), иначе один трек; `repeat` — текущий трек по кругу.
    AudioMode { list: bool, repeat: bool },
    /// Громкость, 0–100.
    AudioVolume { volume: u8 },
    AudioRemove { id: u64 },
    AudioMove { id: u64, up: bool },
    AudioClear,
    /// Видео из списка: по окончании начинать заново (значок повтора в строке списка).
    VideoRepeat { id: u64, on: bool },
    /// Увеличение слайда (PDF, картинка): 1 — крупнее, −1 — мельче, 0 — весь слайд.
    Zoom { step: i32 },
    /// Сдвиг увеличенного слайда: −1 / 0 / 1 по горизонтали и вертикали (на треть видимой части).
    Pan { dx: i32, dy: i32 },
    /// Курсор мыши на экране показа: виден при движении (иначе всегда скрыт).
    Cursor { on: bool },
    /// Видео или звук на слайде PowerPoint (`MediaInfo::id`): запустить / пауза / стоп.
    PptMedia { id: i32, action: MediaAction },
    /// Ручное восстановление фокуса слайд-шоу PowerPoint на компьютере показа.
    /// Не открывает презентацию заново, не переключает слайды и не закрывает окна.
    RestorePptFocus,
    /// Ручное восстановление фокуса сцены (PDF, картинки, видео) на компьютере показа.
    /// Отдельная команда — чтобы старые клиенты продолжали слать понятную им.
    RestoreStageFocus,
    /// Восстановление фокуса текущего окна показа: сервер сам выбирает, какое окно
    /// активировать (слайд-шоу PowerPoint, в том числе увеличенное, или сцену).
    RestoreFocus,
    /// Сменить движок отрисовки PDF на компьютере показа.
    SetPdfEngine { engine: String },
}

/// Наблюдение за фокусом окна показа: окна слайд-шоу PowerPoint или сцены PDF.
/// Новое необязательное поле — старые серверы/клиенты могут его не передавать.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub enum PptFocus {
    /// Нет активного окна показа или фокус пока неизвестен.
    #[default]
    Unknown,
    Ok,
    Lost { window: String },
    Restoring { window: String },
    RestoreFailed { window: String },
}


#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum MediaAction {
    Play,
    Pause,
    Stop,
}

/// Видео или звук на текущем слайде PowerPoint.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct MediaInfo {
    pub id: i32,
    pub name: String,
    pub video: bool,
    /// 0 — играет, 1 — пауза, 2 — остановлено, 3 — не запускалось.
    pub state: u8,
    /// Позиция и длительность, с.
    pub pos: u32,
    pub dur: u32,
    /// Где на слайде: лево, верх, право, низ в долях — для рамок на миниатюре у оператора.
    pub rect: [f32; 4],
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub enum AudioState {
    #[default]
    Stopped,
    Playing,
    Paused,
    /// Идёт плавное затухание после «Стоп».
    Stopping,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct TrackInfo {
    pub id: u64,
    pub name: String,
    /// SHA-256 содержимого; пусто у старого сервера или пока хеш вычисляется.
    #[serde(default)]
    pub sha256: String,
}

/// Состояние плеера на сервере.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct AudioInfo {
    pub tracks: Vec<TrackInfo>,
    /// Трек «музыки» (выбран для игры), его состояние, позиция и длительность в секундах.
    pub current: Option<u64>,
    pub state: AudioState,
    pub pos: u32,
    pub dur: u32,
    /// Вставка, пока она звучит (музыка на это время на паузе).
    pub insert: Option<u64>,
    pub insert_state: AudioState,
    pub insert_pos: u32,
    pub insert_dur: u32,
    pub list: bool,
    pub repeat: bool,
    pub volume: u8,
}

impl Default for AudioInfo {
    fn default() -> Self {
        Self {
            tracks: Vec::new(),
            current: None,
            state: AudioState::Stopped,
            pos: 0,
            dur: 0,
            insert: None,
            insert_state: AudioState::Stopped,
            insert_pos: 0,
            insert_dur: 0,
            list: true,
            repeat: false,
            volume: 100,
        }
    }
}

/// Что на сцене сервера, когда показа нет.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub enum Screen {
    #[default]
    Background,
    Clock,
    Timer,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct TimerInfo {
    /// Обратный отсчёт; иначе секундомер.
    pub countdown: bool,
    /// Длительность обратного отсчёта, с.
    pub total: u32,
    /// Сколько прошло на момент отправки состояния, мс. Пока таймер идёт, клиент досчитывает сам.
    pub elapsed: u64,
    pub running: bool,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum VideoState {
    /// Видео загружается.
    Loading,
    /// Загружено и стоит на паузе за фоном — запустится сразу по пробелу или «Старт».
    Armed,
    Playing,
    Paused,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct VideoInfo {
    pub state: VideoState,
    /// Позиция и длительность в секундах.
    pub pos: u32,
    pub dur: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ItemInfo {
    pub id: u64,
    pub name: String,
    pub kind: String,
    pub pages: usize,
    pub ready: bool,
    /// Пусто, если всё в порядке; иначе текст состояния или ошибки.
    pub status: String,
    /// Видео: по окончании начинать заново.
    #[serde(default)]
    pub repeat: bool,
    /// PPTX: видео и звук по ссылке на файлы, которых нет на сервере («файл (слайд N)»).
    #[serde(default)]
    pub linked: Vec<String>,
    /// SHA-256 исходного файла для сопоставления разных локальных ID.
    #[serde(default)]
    pub sha256: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct StateMsg {
    pub items: Vec<ItemInfo>,
    pub active: Option<u64>,
    pub page: usize,
    pub pages: usize,
    /// Сообщение сервера для оператора (например, ошибка PowerPoint).
    #[serde(default)]
    pub message: String,
    /// Состояние видео, если сейчас открыто видео.
    #[serde(default)]
    pub video: Option<VideoInfo>,
    /// Экран сцены без показа: фон, часы или таймер.
    #[serde(default)]
    pub screen: Screen,
    #[serde(default)]
    pub timer: TimerInfo,
    #[serde(default)]
    pub audio: AudioInfo,
    /// Выбранный фон сцены (имя исходного файла); пусто — стандартный.
    #[serde(default)]
    pub background: String,
    /// SHA-256 выбранного файла фона; пусто для стандартного или пока хеш вычисляется.
    #[serde(default)]
    pub background_sha256: String,
    /// Увеличение слайда (1 — весь; 0 — сервер старой версии) и видимая часть страницы
    /// (лево, верх, право, низ в долях) — для рамки на миниатюре у оператора.
    #[serde(default)]
    pub zoom: f32,
    #[serde(default)]
    pub view: [f32; 4],
    /// Курсор на экране показа виден при движении мыши (галочка «Показать курсор»).
    #[serde(default)]
    pub cursor: bool,
    /// Видео и звук на текущем слайде PowerPoint (их запускают кнопками — мыши на экране показа нет).
    #[serde(default)]
    pub media: Vec<MediaInfo>,
    /// Состояние фокуса PowerPoint на компьютере показа.
    #[serde(default)]
    pub ppt_focus: PptFocus,
    /// Действующий движок PDF на сервере. Нет поля — старый сервер без удалённой смены движка.
    #[serde(default)]
    pub pdf_engine: Option<String>,
    #[serde(default)]
    pub pdf_engine_error: Option<String>,
    /// Версия программы сервера (пусто — старый сервер, без сверки версий): клиент предупреждает о расхождении.
    #[serde(default)]
    pub version: String,
}

/// Миниатюры текущего и следующего слайда: (элемент, страница с нуля, JPEG).
pub type Thumbs = Arc<Vec<(u64, usize, Arc<Vec<u8>>)>>;

/// Миниатюра уходит клиенту бинарным кадром: id (8 байт LE), страница (4 байта LE), JPEG.
fn thumb_frame(id: u64, page: usize, jpg: &[u8]) -> Message {
    let mut b = Vec::with_capacity(12 + jpg.len());
    b.extend_from_slice(&id.to_le_bytes());
    b.extend_from_slice(&(page as u32).to_le_bytes());
    b.extend_from_slice(jpg);
    Message::binary(b)
}

fn parse_thumb(b: &[u8]) -> Option<(u64, usize, &[u8])> {
    let id = u64::from_le_bytes(b.get(..8)?.try_into().ok()?);
    let page = u32::from_le_bytes(b.get(8..12)?.try_into().ok()?) as usize;
    Some((id, page, &b[12..]))
}

/// Картинка (JPEG, PNG) → изображение для текстуры egui.
pub fn decode_image(data: &[u8]) -> Option<eframe::egui::ColorImage> {
    let img = image::load_from_memory(data).ok()?.to_rgba8();
    Some(eframe::egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw()))
}

/// Запрос на файл, уже зарегистрированный на основном сервере.
/// ID и SHA-256 проверяются в GUI-потоке сервера перед передачей пути сетевому потоку.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind")]
pub enum DownloadTarget {
    Item { id: u64, sha256: String },
    Audio { id: u64, sha256: String },
    Background { sha256: String },
}

impl DownloadTarget {
    pub fn sha256(&self) -> &str {
        match self {
            Self::Item { sha256, .. } | Self::Audio { sha256, .. } | Self::Background { sha256 } => sha256,
        }
    }

    pub fn key(&self) -> String {
        match self {
            Self::Item { id, sha256 } => format!("item:{id}:{sha256}"),
            Self::Audio { id, sha256 } => format!("audio:{id}:{sha256}"),
            Self::Background { sha256 } => format!("background:{sha256}"),
        }
    }
}

#[derive(Debug)]
pub struct DownloadFile {
    pub name: String,
    pub path: PathBuf,
    pub sha256: String,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(tag = "t")]
enum C2S {
    /// `upload` — соединение только для загрузки файлов: не считается клиентом, состояние по нему не шлём.
    Hello {
        password: String,
        #[serde(default)]
        upload: bool,
        /// Версия программы клиента (пусто — старый клиент, без сверки версий).
        #[serde(default)]
        version: String,
    },
    Cmd { cmd: Cmd },
    /// `background` — это картинка фона сцены, а не файл для списка.
    UploadBegin {
        name: String,
        size: u64,
        #[serde(default)]
        background: bool,
    },
    UploadEnd,
    /// Потоково получить зарегистрированный материал по отдельному соединению.
    Download { target: DownloadTarget },
    /// Замер задержки: сервер сразу отвечает `Pong` с тем же `ts`.
    Ping { ts: u64 },
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(tag = "t")]
enum S2C {
    Welcome,
    Denied { reason: String },
    State { state: StateMsg },
    UploadOk { name: String, #[serde(default)] sha256: String },
    UploadErr { name: String, msg: String },
    DownloadBegin { name: String, size: u64, sha256: String },
    DownloadEnd { sha256: String },
    DownloadErr { msg: String },
    Pong { ts: u64 },
    /// Показатели компьютера-сервера (раз в 2 с).
    Health { health: HealthInfo },
}

fn js<T: Serialize>(v: &T) -> Message {
    Message::text(serde_json::to_string(v).unwrap_or_default())
}

// ---------------------------------------------------------------- сервер

pub enum SrvEvent {
    Started,
    Failed(String),
    Clients(usize),
    Cmd(Cmd),
    File { name: String, path: PathBuf, sha256: String },
    /// Подключился клиент (версия его программы; пусто — старый клиент).
    Hello { version: String },
    /// Принята картинка фона сцены (лежит в рабочей папке, её надо забрать).
    Background { name: String, path: PathBuf, sha256: String },
    /// Клиент просит зарегистрированный файл; GUI проверяет ID и SHA-256.
    Download { target: DownloadTarget, reply: oneshot::Sender<Result<DownloadFile, String>> },
}

struct IncomingUpload {
    name: String,
    path: PathBuf,
    file: tokio::fs::File,
    size: u64,
    got: u64,
    background: bool,
    hash: Sha256,
}

pub struct ServerHandle {
    // pub(crate): тест подсистемы ВКС собирает макет сервера, чтобы проверить
    // остановку исполнителя при смене роли окна (см. vinteo/tests.rs).
    pub(crate) state_tx: watch::Sender<String>,
    pub(crate) health_tx: Arc<watch::Sender<String>>,
    pub(crate) thumbs_tx: watch::Sender<Thumbs>,
    pub(crate) _stop: oneshot::Sender<()>,
}

impl ServerHandle {
    pub fn publish(&self, state: &StateMsg) {
        let s = serde_json::to_string(&S2C::State { state: state.clone() }).unwrap_or_default();
        // Рассылаем только реальные изменения.
        self.state_tx.send_if_modified(|cur| {
            let changed = *cur != s;
            if changed {
                *cur = s;
            }
            changed
        });
    }

    /// Миниатюры, нужные клиентам сейчас (текущий и следующий слайд). Рассылка — только при смене набора.
    pub fn publish_thumbs(&self, thumbs: Vec<(u64, usize, Arc<Vec<u8>>)>) {
        self.thumbs_tx.send_if_modified(|cur| {
            let same = cur.len() == thumbs.len() && cur.iter().zip(&thumbs).all(|(a, b)| (a.0, a.1) == (b.0, b.1));
            if !same {
                *cur = Arc::new(thumbs);
            }
            !same
        });
    }

    /// Функция рассылки показателей клиентам. Её вызывает поток сбора напрямую, а не интерфейс:
    /// если интерфейс сервера зависнет, клиенты всё равно увидят показатели и «программа не отвечает».
    pub fn health_publisher(&self) -> impl Fn(&HealthInfo) + Send + 'static {
        let tx = self.health_tx.clone();
        move |health: &HealthInfo| {
            let s = serde_json::to_string(&S2C::Health { health: health.clone() }).unwrap_or_default();
            tx.send_replace(s);
        }
    }
}

pub fn start_server(
    port: u16,
    password: String,
    dir: PathBuf,
    ev: Sender<SrvEvent>,
    wake: impl Fn() + Send + Sync + 'static,
) -> ServerHandle {
    let (state_tx, state_rx) = watch::channel(String::new());
    let (health_tx, health_rx) = watch::channel(String::new());
    let (thumbs_tx, thumbs_rx) = watch::channel(Thumbs::default());
    let (stop_tx, stop_rx) = oneshot::channel::<()>();
    let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
    std::thread::spawn(move || {
        let rt = match tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build() {
            Ok(rt) => rt,
            Err(e) => {
                let _ = ev.send(SrvEvent::Failed(e.to_string()));
                wake();
                return;
            }
        };
        rt.block_on(async move {
            let listener = match TcpListener::bind(("0.0.0.0", port)).await {
                Ok(l) => l,
                Err(e) => {
                    let _ = ev.send(SrvEvent::Failed(format!("порт {port}: {e}")));
                    wake();
                    return;
                }
            };
            let _ = ev.send(SrvEvent::Started);
            wake();
            let clients = Arc::new(AtomicUsize::new(0));
            let accept = async {
                loop {
                    let Ok((stream, _)) = listener.accept().await else { continue };
                    let (ev, wake, clients) = (ev.clone(), wake.clone(), clients.clone());
                    let (password, dir, state_rx, health_rx) = (password.clone(), dir.clone(), state_rx.clone(), health_rx.clone());
                    let thumbs_rx = thumbs_rx.clone();
                    tokio::spawn(async move {
                        serve_client(stream, password, dir, state_rx, health_rx, thumbs_rx, &ev, &wake, &clients, SERVER_SILENCE).await;
                    });
                }
            };
            tokio::select! { _ = accept => {}, _ = stop_rx => {} }
        });
        // Runtime уничтожается здесь — все соединения закрываются.
    });
    ServerHandle { state_tx, health_tx: Arc::new(health_tx), thumbs_tx, _stop: stop_tx }
}

fn safe_name(name: &str) -> String {
    let n: String = name
        .chars()
        .map(|c| if c.is_control() || "\\/:*?\"<>|".contains(c) { '_' } else { c })
        .collect();
    let n = n.trim().trim_matches('.').to_string();
    if n.is_empty() { "file".into() } else { n }
}

pub fn unique_prefix() -> String {
    static N: AtomicUsize = AtomicUsize::new(0);
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("{ms}_{}", N.fetch_add(1, Ordering::Relaxed))
}

/// Сколько управляющий клиент может молчать (исправный пингует раз в 2 с): дольше —
/// канал мёртв, соединение закрываем сами. Симметрия с клиентом (3.0.2): тихая смерть
/// канала не должна висеть до переполнения TCP-буфера и портить счётчик «N кл.».
const SERVER_SILENCE: Duration = Duration::from_secs(30);

async fn serve_client(
    stream: TcpStream,
    password: String,
    dir: PathBuf,
    mut state_rx: watch::Receiver<String>,
    mut health_rx: watch::Receiver<String>,
    mut thumbs_rx: watch::Receiver<Thumbs>,
    ev: &Sender<SrvEvent>,
    wake: &Arc<dyn Fn() + Send + Sync>,
    clients: &AtomicUsize,
    silence: Duration,
) {
    let _ = stream.set_nodelay(true);
    let Ok(mut ws) = tokio_tungstenite::accept_async(stream).await else { return };

    // Авторизация: первое сообщение обязано быть Hello с верным паролем.
    let hello = tokio::time::timeout(Duration::from_secs(5), ws.next()).await;
    let (ok, upload_only) = match hello {
        Ok(Some(Ok(Message::Text(t)))) => match serde_json::from_str::<C2S>(t.as_str()) {
            Ok(C2S::Hello { password: p, upload, version }) => {
                if p == password && !upload {
                    let _ = ev.send(SrvEvent::Hello { version });
                    wake();
                }
                (p == password, upload)
            }
            _ => (false, false),
        },
        _ => (false, false),
    };
    if !ok {
        let _ = ws.send(js(&S2C::Denied { reason: "Неверный пароль".into() })).await;
        let _ = ws.close(None).await;
        return;
    }
    if ws.send(js(&S2C::Welcome)).await.is_err() {
        return;
    }
    if !upload_only {
        let _ = ev.send(SrvEvent::Clients(clients.fetch_add(1, Ordering::SeqCst) + 1));
        wake();
        let first = state_rx.borrow_and_update().clone();
        if !first.is_empty() {
            let _ = ws.send(Message::text(first)).await;
        }
        thumbs_rx.mark_changed(); // новому клиенту — миниатюры, которые уже есть
    }

    // SHA-256 считается по мере приёма, файл целиком в память не помещается.
    let mut upload: Option<IncomingUpload> = None;
    // Миниатюры из прошлой рассылки — их клиенту уже отправили.
    let mut sent_thumbs: Vec<(u64, usize)> = Vec::new();

    // Тихая смерть канала (симметрия с клиентом): мёртвое соединение закрываем сами.
    // Проверяем только после первого Ping: старые клиенты (до 2.2) и загрузочные
    // соединения на пинги не отвечают — для них молчание норма.
    let mut last_msg = std::time::Instant::now();
    let mut got_ping = false;
    let mut check = tokio::time::interval((silence / 4).clamp(Duration::from_millis(100), Duration::from_secs(5)));
    let mut silent_drop = false;

    loop {
        tokio::select! {
            changed = thumbs_rx.changed(), if !upload_only => {
                if changed.is_err() { break; }
                let set = thumbs_rx.borrow_and_update().clone();
                let mut ok = true;
                for (id, page, jpg) in set.iter().filter(|t| !sent_thumbs.contains(&(t.0, t.1))) {
                    if ws.send(thumb_frame(*id, *page, jpg)).await.is_err() { ok = false; break; }
                }
                if !ok { break; }
                sent_thumbs = set.iter().map(|t| (t.0, t.1)).collect();
            }
            changed = state_rx.changed(), if !upload_only => {
                if changed.is_err() { break; }
                let s = state_rx.borrow_and_update().clone();
                if ws.send(Message::text(s)).await.is_err() { break; }
            }
            changed = health_rx.changed(), if !upload_only => {
                if changed.is_err() { break; }
                let s = health_rx.borrow_and_update().clone();
                if !s.is_empty() && ws.send(Message::text(s)).await.is_err() { break; }
            }
            _ = check.tick() => {
                if got_ping && last_msg.elapsed() > silence {
                    silent_drop = true;
                    break;
                }
            }
            msg = ws.next() => {
                let Some(Ok(msg)) = msg else { break };
                last_msg = std::time::Instant::now();
                match msg {
                    Message::Text(t) => match serde_json::from_str::<C2S>(t.as_str()) {
                        Ok(C2S::Cmd { cmd }) => { let _ = ev.send(SrvEvent::Cmd(cmd)); wake(); }
                        Ok(C2S::Ping { ts }) => {
                            got_ping = true;
                            if ws.send(js(&S2C::Pong { ts })).await.is_err() { break; }
                        }
                        Ok(C2S::UploadBegin { name, size, background }) => {
                            // Второй UploadBegin отменяет прежнюю передачу. Файл закрываем
                            // до удаления — на Windows открытый файл удалить нельзя.
                            if let Some(old) = upload.take() {
                                let old_name = old.name;
                                let old_path = old.path;
                                drop(old.file);
                                let _ = tokio::fs::remove_file(&old_path).await;
                                if ws.send(js(&S2C::UploadErr {
                                    name: old_name,
                                    msg: "загрузка прервана новым UploadBegin".into(),
                                })).await.is_err() { break; }
                            }
                            let name = safe_name(&name);
                            let path = dir.join(format!("{}_{}", unique_prefix(), name));
                            let _ = tokio::fs::create_dir_all(&dir).await;
                            match tokio::fs::File::create(&path).await {
                                Ok(file) => upload = Some(IncomingUpload { name, path, file, size, got: 0, background, hash: Sha256::new() }),
                                Err(e) => {
                                    if ws.send(js(&S2C::UploadErr { name, msg: e.to_string() })).await.is_err() { break; }
                                }
                            }
                        }
                        Ok(C2S::UploadEnd) => {
                            if let Some(mut u) = upload.take() {
                                let flush_result = u.file.flush().await;
                                drop(u.file);
                                if let Err(e) = flush_result {
                                    let _ = tokio::fs::remove_file(&u.path).await;
                                    if ws.send(js(&S2C::UploadErr {
                                        name: u.name, msg: format!("ошибка сохранения файла: {e}"),
                                    })).await.is_err() { break; }
                                } else if u.got == u.size {
                                    let sha256 = hex_digest(u.hash.finalize());
                                    let name = u.name.clone();
                                    let path = u.path.clone();
                                    let _ = ev.send(if u.background {
                                        SrvEvent::Background { name: name.clone(), path, sha256: sha256.clone() }
                                    } else {
                                        SrvEvent::File { name: name.clone(), path, sha256: sha256.clone() }
                                    });
                                    wake();
                                    if ws.send(js(&S2C::UploadOk { name, sha256 })).await.is_err() { break; }
                                } else {
                                    let _ = tokio::fs::remove_file(&u.path).await;
                                    let msg = format!("получено {} из {} байт", u.got, u.size);
                                    if ws.send(js(&S2C::UploadErr { name: u.name, msg })).await.is_err() { break; }
                                }
                            }
                        }
                        Ok(C2S::Download { target }) => {
                            let (reply, answer) = oneshot::channel();
                            let _ = ev.send(SrvEvent::Download { target: target.clone(), reply });
                            wake();
                            let file = match tokio::time::timeout(Duration::from_secs(5), answer).await {
                                Ok(Ok(Ok(file))) => Ok(file),
                                Ok(Ok(Err(msg))) => Err(msg),
                                _ => Err("материал не зарегистрирован, изменился или недоступен".into()),
                            };
                            match file {
                                Ok(file) => {
                                    if let Err(msg) = send_download(&mut ws, &file).await {
                                        let _ = ws.send(js(&S2C::DownloadErr { msg })).await;
                                        break;
                                    }
                                }
                                Err(msg) => {
                                    if ws.send(js(&S2C::DownloadErr { msg })).await.is_err() { break; }
                                }
                            }
                        }
                        _ => {}
                    },
                    Message::Binary(b) => {
                        if let Some(mut u) = upload.take() {
                            let len = b.len() as u64;
                            // Проверяем до записи: лишние байты не попадают на диск даже
                            // временно. Вычитание заодно защищает от переполнения u64.
                            if len > u.size.saturating_sub(u.got) {
                                let name = u.name;
                                let path = u.path;
                                drop(u.file);
                                let _ = tokio::fs::remove_file(&path).await;
                                let msg = format!(
                                    "превышен размер загрузки: получено {}, блок {len}, ожидается {} байт", u.got, u.size
                                );
                                if ws.send(js(&S2C::UploadErr { name, msg })).await.is_err() { break; }
                            } else {
                                match u.file.write_all(&b).await {
                                    Ok(()) => {
                                        u.got += len;
                                        u.hash.update(&b);
                                        upload = Some(u);
                                    }
                                    Err(e) => {
                                        let name = u.name;
                                        let path = u.path;
                                        drop(u.file);
                                        let _ = tokio::fs::remove_file(&path).await;
                                        if ws.send(js(&S2C::UploadErr {
                                            name, msg: format!("ошибка записи файла: {e}"),
                                        })).await.is_err() { break; }
                                    }
                                }
                            }
                        }
                    }
                    Message::Close(_) => break,
                    _ => {}
                }
            }
        }
    }
    // Недокачанный файл не оставляем.
    if let Some(u) = upload.take() {
        let path = u.path;
        drop(u.file);
        let _ = tokio::fs::remove_file(&path).await;
    }
    if silent_drop {
        crate::jlog!("Клиент молчит {} с — соединение закрыто сервером", last_msg.elapsed().as_secs());
    }
    if !upload_only {
        let _ = ev.send(SrvEvent::Clients(clients.fetch_sub(1, Ordering::SeqCst) - 1));
        wake();
    }
}

// ---------------------------------------------------------------- клиент

pub enum CliEvent {
    Connected,
    /// Соединение не установлено или разорвано; текст причины.
    Closed(String),
    State(StateMsg),
    Progress { name: String, sent: u64, total: u64 },
    UploadOk { name: String, sha256: String },
    UploadErr { name: String, msg: String },
    /// Задержка связи (пинг туда и обратно), мс.
    Rtt(u32),
    Health(HealthInfo),
    /// Миниатюра слайда (уже раскодирована).
    Thumb { id: u64, page: usize, image: eframe::egui::ColorImage },
}

pub enum CliReq {
    Cmd(Cmd),
    Upload(PathBuf),
    /// Загрузить картинку фона сцены на сервер.
    UploadBackground(PathBuf),
}

enum ClientTx {
    Unbounded(tmpsc::UnboundedSender<CliReq>),
    Bounded(tmpsc::Sender<CliReq>),
}

enum ClientRx {
    Unbounded(tmpsc::UnboundedReceiver<CliReq>),
    Bounded(tmpsc::Receiver<CliReq>),
}

impl ClientRx {
    async fn recv(&mut self) -> Option<CliReq> {
        match self {
            Self::Unbounded(rx) => rx.recv().await,
            Self::Bounded(rx) => rx.recv().await,
        }
    }
}

/// Пока жив этот объект — живо соединение.
pub struct ClientHandle {
    tx: ClientTx,
}

impl ClientHandle {
    /// У резерва `false` означает переполнение ограниченной очереди или обрыв.
    /// Для основного клиента маршрут и неограниченная очередь остаются прежними.
    pub fn send(&self, req: CliReq) -> bool {
        match &self.tx {
            ClientTx::Unbounded(tx) => tx.send(req).is_ok(),
            ClientTx::Bounded(tx) => tx.try_send(req).is_ok(),
        }
    }
}

#[derive(Clone, Copy)]
pub struct ClientOptions {
    pub decode_thumbnails: bool,
    pub queue_capacity: Option<usize>,
}

impl Default for ClientOptions {
    fn default() -> Self {
        Self { decode_thumbnails: true, queue_capacity: None }
    }
}

pub fn start_client(
    host: String,
    port: u16,
    password: String,
    ev: Sender<CliEvent>,
    wake: impl Fn() + Send + Sync + 'static,
) -> ClientHandle {
    start_client_with_options(host, port, password, ev, wake, ClientOptions::default())
}

pub fn start_client_with_options(
    host: String,
    port: u16,
    password: String,
    ev: Sender<CliEvent>,
    wake: impl Fn() + Send + Sync + 'static,
    options: ClientOptions,
) -> ClientHandle {
    let (tx, rx) = match options.queue_capacity {
        Some(capacity) => {
            let (tx, rx) = tmpsc::channel(capacity);
            (ClientTx::Bounded(tx), ClientRx::Bounded(rx))
        }
        None => {
            let (tx, rx) = tmpsc::unbounded_channel();
            (ClientTx::Unbounded(tx), ClientRx::Unbounded(rx))
        }
    };
    std::thread::spawn(move || {
        let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
            Ok(rt) => rt,
            Err(e) => {
                let _ = ev.send(CliEvent::Closed(e.to_string()));
                wake();
                return;
            }
        };
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
        let reason = rt.block_on(client_task_rx(host, port, password, rx, &ev, &wake, SILENCE, options.decode_thumbnails));
        let _ = ev.send(CliEvent::Closed(reason));
        wake();
    });
    ClientHandle { tx }
}

/// Соединение клиента с сервером (ws://, без TLS).
type ClientWs = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<TcpStream>>;

/// Отправить сообщение серверу. Зависшая отправка (мёртвый TCP, буфер полон) —
/// то же, что обрыв: не виснем в ожидании, пока TCP сам сдастся, а разрываем соединение.
async fn send_json(ws: &mut ClientWs, msg: &C2S) -> bool {
    matches!(tokio::time::timeout(Duration::from_secs(5), ws.send(js(msg))).await, Ok(Ok(())))
}

/// Сколько сервер может молчать при живых понгах, прежде чем соединение считать мёртвым.
const SILENCE: Duration = Duration::from_secs(10);

#[cfg(test)]
pub(crate) async fn client_task(
    host: String,
    port: u16,
    password: String,
    rx: tmpsc::UnboundedReceiver<CliReq>,
    ev: &Sender<CliEvent>,
    wake: &Arc<dyn Fn() + Send + Sync>,
    // Тихая смерть канала: молчание сервера дольше этого срока — обрыв.
    silence: Duration,
) -> String {
    client_task_rx(host, port, password, ClientRx::Unbounded(rx), ev, wake, silence, true).await
}

async fn client_task_rx(
    host: String,
    port: u16,
    password: String,
    mut rx: ClientRx,
    ev: &Sender<CliEvent>,
    wake: &Arc<dyn Fn() + Send + Sync>,
    silence: Duration,
    decode_thumbnails: bool,
) -> String {
    let url = format!("ws://{host}:{port}");
    // Загрузки — отдельной задачей по своему соединению: команды не ждут, пока едет большой файл.
    let (up_tx, up_rx) = tmpsc::unbounded_channel::<(PathBuf, bool)>();
    let uploader = tokio::spawn(upload_worker(url.clone(), password.clone(), up_rx, ev.clone(), wake.clone()));
    let _stop_uploader = AbortOnDrop(uploader);
    let conn = tokio::time::timeout(Duration::from_secs(5), tokio_tungstenite::connect_async(&url)).await;
    let mut ws = match conn {
        Ok(Ok((ws, _))) => ws,
        Ok(Err(e)) => return format!("Не удалось подключиться к {host}:{port} ({e})"),
        Err(_) => return format!("Сервер {host}:{port} не отвечает"),
    };
    if ws.send(js(&C2S::Hello { password, upload: false, version: env!("CARGO_PKG_VERSION").into() })).await.is_err() {
        return "Соединение разорвано".into();
    }
    match tokio::time::timeout(Duration::from_secs(5), ws.next()).await {
        Ok(Some(Ok(Message::Text(t)))) => match serde_json::from_str::<S2C>(t.as_str()) {
            Ok(S2C::Welcome) => {}
            Ok(S2C::Denied { reason }) => return reason,
            _ => return "Неожиданный ответ сервера".into(),
        },
        _ => return "Сервер не ответил на авторизацию".into(),
    }
    let _ = ev.send(CliEvent::Connected);
    wake();

    // Пинг раз в 2 с: задержка связи и признак того, что сервер жив.
    let started = std::time::Instant::now();
    let mut ping = tokio::time::interval(Duration::from_secs(2));
    // Соединение может умереть тихо (пропал Wi-Fi, закрылся NAT-канал): TCP узнаёт
    // об ошибке минутами, наши понги «уходят» в буфер без ответа, и автопереподключение
    // не начиналось, пока TCP не сдастся сам. Поэтому следим за последним ответом
    // сервера: молчание дольше `silence` — обрываем соединение сами. Проверяем только
    // после первого полученного Pong: старые серверы на пинги не отвечают, и молчание
    // для них — норма.
    let mut last_reply = std::time::Instant::now();
    let mut got_pong = false;
    let mut reason = String::new();
    loop {
        tokio::select! {
            _ = ping.tick() => {
                let quiet = last_reply.elapsed();
                if got_pong && quiet > silence {
                    reason = format!("Сервер не отвечает {} с — соединение разорвано", quiet.as_secs());
                    break;
                }
                let t = started.elapsed().as_millis() as u64;
                if !send_json(&mut ws, &C2S::Ping { ts: t }).await { break; }
            }
            req = rx.recv() => {
                let Some(req) = req else {
                    let _ = tokio::time::timeout(Duration::from_secs(2), ws.close(None)).await;
                    return String::new(); // отключились сами
                };
                match req {
                    CliReq::Cmd(cmd) => {
                        if !send_json(&mut ws, &C2S::Cmd { cmd }).await { break; }
                    }
                    CliReq::Upload(path) => {
                        let _ = up_tx.send((path, false));
                    }
                    CliReq::UploadBackground(path) => {
                        let _ = up_tx.send((path, true));
                    }
                }
            }
            msg = ws.next() => {
                let Some(Ok(msg)) = msg else { break };
                last_reply = std::time::Instant::now();
                match msg {
                    Message::Text(t) => match serde_json::from_str::<S2C>(t.as_str()) {
                        Ok(S2C::State { state }) => { let _ = ev.send(CliEvent::State(state)); wake(); }
                        Ok(S2C::UploadOk { name, sha256 }) => { let _ = ev.send(CliEvent::UploadOk { name, sha256 }); wake(); }
                        Ok(S2C::UploadErr { name, msg }) => { let _ = ev.send(CliEvent::UploadErr { name, msg }); wake(); }
                        Ok(S2C::Pong { ts }) => {
                            got_pong = true;
                            let ms = (started.elapsed().as_millis() as u64).saturating_sub(ts);
                            let _ = ev.send(CliEvent::Rtt(ms.min(u32::MAX as u64) as u32));
                            wake();
                        }
                        Ok(S2C::Health { health }) => { let _ = ev.send(CliEvent::Health(health)); wake(); }
                        _ => {}
                    },
                    Message::Binary(b) => {
                        if decode_thumbnails {
                            if let Some((id, page, image)) = parse_thumb(&b).and_then(|(id, page, jpg)| Some((id, page, decode_image(jpg)?))) {
                                let _ = ev.send(CliEvent::Thumb { id, page, image });
                                wake();
                            }
                        }
                    }
                    Message::Close(_) => break,
                    _ => {}
                }
            }
        }
    }
    if reason.is_empty() { "Соединение с сервером потеряно".into() } else { reason }
}

/// Автономный загрузчик сохраняется для целевых loopback-тестов существующего протокола.
#[cfg(test)]
pub struct Uploader {
    tx: tmpsc::UnboundedSender<(PathBuf, bool)>,
}

#[cfg(test)]
impl Uploader {
    pub fn send(&self, path: PathBuf) {
        let _ = self.tx.send((path, false));
    }
}

#[cfg(test)]
pub fn start_uploader(host: String, port: u16, password: String, ev: Sender<CliEvent>, wake: impl Fn() + Send + Sync + 'static) -> Uploader {
    let (tx, rx) = tmpsc::unbounded_channel();
    std::thread::spawn(move || {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
        rt.block_on(upload_worker(format!("ws://{host}:{port}"), password, rx, ev, wake));
    });
    Uploader { tx }
}

/// Останавливает задачу, когда клиент отключается.
struct AbortOnDrop(tokio::task::JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Загрузки файлов по отдельному соединению (помечено `upload`): по очереди, соединение
/// открывается при первой загрузке и переоткрывается, если оборвалось.
async fn upload_worker(
    url: String,
    password: String,
    mut rx: tmpsc::UnboundedReceiver<(PathBuf, bool)>,
    ev: Sender<CliEvent>,
    wake: Arc<dyn Fn() + Send + Sync>,
) {
    let mut conn: Option<tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<TcpStream>>> = None;
    while let Some((path, background)) = rx.recv().await {
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if conn.is_none() {
            conn = open_upload_conn(&url, &password).await.ok();
        }
        let result = match conn.as_mut() {
            Some(ws) => {
                upload(ws, &path, &name, background, |sent, total| {
                    let _ = ev.send(CliEvent::Progress { name: name.clone(), sent, total });
                    wake();
                }).await
            }
            None => Err("не удалось открыть соединение для передачи файла".into()),
        };
        let result = match (result, conn.as_mut()) {
            // Ответ сервера о приёме файла (по этому соединению ничего другого не приходит).
            (Ok(()), Some(ws)) => match tokio::time::timeout(Duration::from_secs(120), wait_upload_reply(ws)).await {
                Ok(Ok(Ok(sha256))) => Ok(sha256),
                Ok(Ok(Err(msg))) => Err(msg),
                Ok(Err(e)) => Err(e),
                Err(_) => Err("сервер не подтвердил приём файла".into()),
            },
            (Ok(()), None) => Ok(String::new()),
            (Err(e), _) => Err(e),
        };
        match result {
            Ok(sha256) => {
                let _ = ev.send(CliEvent::UploadOk { name, sha256 });
            }
            Err(msg) => {
                conn = None; // при следующей загрузке — новое соединение
                let _ = ev.send(CliEvent::UploadErr { name, msg });
            }
        }
        wake();
    }
}

async fn open_upload_conn(
    url: &str,
    password: &str,
) -> Result<tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<TcpStream>>, String> {
    let (mut ws, _) = tokio::time::timeout(Duration::from_secs(5), tokio_tungstenite::connect_async(url))
        .await
        .map_err(|_| "сервер не отвечает".to_string())?
        .map_err(|e| e.to_string())?;
    ws.send(js(&C2S::Hello { password: password.to_string(), upload: true, version: env!("CARGO_PKG_VERSION").into() })).await.map_err(|e| e.to_string())?;
    match tokio::time::timeout(Duration::from_secs(5), ws.next()).await {
        Ok(Some(Ok(Message::Text(t)))) => match serde_json::from_str::<S2C>(t.as_str()) {
            Ok(S2C::Welcome) => Ok(ws),
            Ok(S2C::Denied { reason }) => Err(reason),
            _ => Err("неожиданный ответ сервера".into()),
        },
        _ => Err("сервер не ответил на авторизацию".into()),
    }
}

/// Ждём UploadOk / UploadErr; состояние и показатели (если сервер старой версии их шлёт) пропускаем.
async fn wait_upload_reply<S>(ws: &mut tokio_tungstenite::WebSocketStream<S>) -> Result<Result<String, String>, String>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    while let Some(msg) = ws.next().await {
        if let Ok(Message::Text(t)) = msg {
            match serde_json::from_str::<S2C>(t.as_str()) {
                Ok(S2C::UploadOk { sha256, .. }) => return Ok(Ok(sha256)),
                Ok(S2C::UploadErr { msg, .. }) => return Ok(Err(msg)),
                _ => {}
            }
        } else if msg.is_err() {
            break;
        }
    }
    Err("соединение для передачи файла оборвалось".into())
}

async fn send_frame<S>(ws: &mut tokio_tungstenite::WebSocketStream<S>, msg: Message) -> Result<(), String>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    match tokio::time::timeout(Duration::from_secs(10), ws.send(msg)).await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(e)) => Err(e.to_string()),
        Err(_) => Err("таймаут передачи файла".into()),
    }
}

async fn upload<S>(
    ws: &mut tokio_tungstenite::WebSocketStream<S>,
    path: &PathBuf,
    name: &str,
    background: bool,
    mut progress: impl FnMut(u64, u64),
) -> Result<(), String>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let mut f = tokio::fs::File::open(path).await.map_err(|e| e.to_string())?;
    let total = f.metadata().await.map_err(|e| e.to_string())?.len();
    send_frame(ws, js(&C2S::UploadBegin { name: name.to_string(), size: total, background })).await?;
    let mut buf = vec![0u8; CHUNK];
    let mut sent = 0u64;
    loop {
        let n = f.read(&mut buf).await.map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        send_frame(ws, Message::binary(buf[..n].to_vec())).await?;
        sent += n as u64;
        progress(sent, total);
    }
    send_frame(ws, js(&C2S::UploadEnd)).await?;
    Ok(())
}

fn hex_digest(digest: impl AsRef<[u8]>) -> String {
    digest.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn sha256_file_blocking(path: &Path) -> Result<String, String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut hash = Sha256::new();
    let mut buf = vec![0u8; CHUNK];
    loop {
        let n = file.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    Ok(hex_digest(hash.finalize()))
}

async fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = tokio::fs::File::open(path).await.map_err(|e| e.to_string())?;
    let mut hash = Sha256::new();
    let mut buf = vec![0u8; CHUNK];
    loop {
        let n = file.read(&mut buf).await.map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    Ok(hex_digest(hash.finalize()))
}

async fn send_download<S>(ws: &mut tokio_tungstenite::WebSocketStream<S>, file: &DownloadFile) -> Result<(), String>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let mut input = tokio::fs::File::open(&file.path).await.map_err(|e| e.to_string())?;
    let size = input.metadata().await.map_err(|e| e.to_string())?.len();
    send_frame(ws, js(&S2C::DownloadBegin { name: file.name.clone(), size, sha256: file.sha256.clone() })).await?;
    let mut hash = Sha256::new();
    let mut buf = vec![0u8; CHUNK];
    loop {
        let n = input.read(&mut buf).await.map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
        send_frame(ws, Message::binary(buf[..n].to_vec())).await?;
    }
    let actual = hex_digest(hash.finalize());
    if actual != file.sha256 {
        return Err("содержимое файла изменилось во время чтения".into());
    }
    send_frame(ws, js(&S2C::DownloadEnd { sha256: actual })).await
}

#[derive(Clone, Debug)]
pub struct MirrorRequest {
    pub id: u64,
    pub target: DownloadTarget,
    pub name: String,
    pub sha256: String,
    /// Операторский оригинал используется только после проверки содержимого.
    pub local: Option<PathBuf>,
}

pub enum MirrorEvent {
    Started { id: u64 },
    Progress { id: u64, sent: u64, total: u64 },
    Detail { id: u64, message: String },
    Done { id: u64 },
    Retry { id: u64, attempt: u32, message: String },
    Failed { id: u64, message: String },
}

pub struct MirrorHandle {
    tx: tmpsc::Sender<MirrorRequest>,
}

impl MirrorHandle {
    pub fn send(&self, request: MirrorRequest) -> bool {
        self.tx.try_send(request).is_ok()
    }
}

#[derive(Clone, PartialEq)]
pub struct MirrorEndpoint {
    pub host: String,
    pub port: u16,
    pub password: String,
}

impl MirrorEndpoint {
    fn url(&self) -> String {
        format!("ws://{}:{}", self.host, self.port)
    }
}

/// Независимый работник файлов резерва. Очередь ограничена; каждая передача
/// имеет три попытки, а управляющие соединения обоих серверов здесь не используются.
pub fn start_mirror(
    primary: MirrorEndpoint,
    reserve: MirrorEndpoint,
    ev: Sender<MirrorEvent>,
    wake: impl Fn() + Send + Sync + 'static,
) -> MirrorHandle {
    let (tx, rx) = tmpsc::channel(4);
    std::thread::spawn(move || {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
        rt.block_on(mirror_worker(primary, reserve, rx, ev, wake));
    });
    MirrorHandle { tx }
}

async fn mirror_worker(
    primary: MirrorEndpoint,
    reserve: MirrorEndpoint,
    mut rx: tmpsc::Receiver<MirrorRequest>,
    ev: Sender<MirrorEvent>,
    wake: Arc<dyn Fn() + Send + Sync>,
) {
    while let Some(request) = rx.recv().await {
        let id = request.id;
        let _ = ev.send(MirrorEvent::Started { id });
        wake();
        let mut final_error = String::new();
        for attempt in 1..=3 {
            match mirror_request(&request, &primary, &reserve, &ev, &wake).await {
                Ok(()) => {
                    final_error.clear();
                    break;
                }
                Err(message) => {
                    final_error = message;
                    if final_error == "Неверный пароль" {
                        break;
                    }
                    if attempt < 3 {
                        let _ = ev.send(MirrorEvent::Retry { id, attempt, message: final_error.clone() });
                        wake();
                        tokio::time::sleep(Duration::from_secs(attempt as u64)).await;
                    }
                }
            }
        }
        let _ = ev.send(if final_error.is_empty() {
            MirrorEvent::Done { id }
        } else {
            MirrorEvent::Failed { id, message: final_error }
        });
        wake();
    }
}

async fn mirror_request(
    request: &MirrorRequest,
    primary: &MirrorEndpoint,
    reserve: &MirrorEndpoint,
    ev: &Sender<MirrorEvent>,
    wake: &Arc<dyn Fn() + Send + Sync>,
) -> Result<(), String> {
    let mut path = None;
    if let Some(local) = &request.local {
        match sha256_file(local).await {
            Ok(hash) if hash == request.sha256 => path = Some(local.clone()),
            Ok(_) => {
                let _ = ev.send(MirrorEvent::Detail { id: request.id, message: "локальный файл с тем же именем имеет другое содержимое; читаю основной сервер".into() });
                wake();
            }
            Err(_) => {}
        }
    }
    let mut temporary = None;
    if path.is_none() {
        let mut ws = open_upload_conn(&primary.url(), &primary.password).await?;
        let file = download_to_file(&mut ws, &request.target, request.id, ev, wake).await?;
        temporary = Some(file.clone());
        path = Some(file);
    }
    let path = path.ok_or_else(|| "нет источника файла".to_string())?;
    let result = async {
        let mut ws = open_upload_conn(&reserve.url(), &reserve.password).await?;
        let background = matches!(request.target, DownloadTarget::Background { .. });
        upload(&mut ws, &path, &request.name, background, |sent, total| {
            let _ = ev.send(MirrorEvent::Progress { id: request.id, sent, total });
            wake();
        })
        .await?;
        match tokio::time::timeout(Duration::from_secs(120), wait_upload_reply(&mut ws)).await {
            Ok(Ok(Ok(hash))) if hash == request.sha256 => Ok(()),
            Ok(Ok(Ok(hash))) if hash.is_empty() => Err("резервный сервер не поддерживает SHA-256; обновите Presentator".into()),
            Ok(Ok(Ok(_))) => Err("резервный сервер подтвердил другое содержимое".into()),
            Ok(Ok(Err(msg))) => Err(msg),
            Ok(Err(msg)) => Err(msg),
            Err(_) => Err("резервный сервер не подтвердил приём файла".into()),
        }
    }
    .await;
    if let Some(path) = temporary {
        let _ = tokio::fs::remove_file(path).await;
    }
    result
}

async fn download_to_file(
    ws: &mut ClientWs,
    target: &DownloadTarget,
    id: u64,
    ev: &Sender<MirrorEvent>,
    wake: &Arc<dyn Fn() + Send + Sync>,
) -> Result<PathBuf, String> {
    send_frame(ws, js(&C2S::Download { target: target.clone() })).await?;
    let (_name, size, sha256) = match tokio::time::timeout(Duration::from_secs(10), ws.next()).await {
        Ok(Some(Ok(Message::Text(text)))) => match serde_json::from_str::<S2C>(text.as_str()) {
            Ok(S2C::DownloadBegin { name, size, sha256 }) => (name, size, sha256),
            Ok(S2C::DownloadErr { msg }) => return Err(msg),
            _ => return Err("неожиданный ответ основного сервера".into()),
        },
        Ok(Some(Err(e))) => return Err(e.to_string()),
        Ok(None) => return Err("основной сервер закрыл передачу".into()),
        Err(_) => return Err("основной сервер не поддерживает передачу зарегистрированных файлов или не отвечает".into()),
        _ => return Err("неожиданный ответ основного сервера".into()),
    };
    if sha256 != target.sha256() || sha256.is_empty() {
        return Err("основной сервер вернул неожиданный SHA-256".into());
    }
    let base = std::env::temp_dir().join(format!("presentator_mirror_{}_{}", std::process::id(), unique_prefix()));
    let part = base.with_extension("part");
    let result = download_contents(ws, &part, size, &sha256, id, ev, wake).await;
    match result {
        Ok(()) => {
            match tokio::fs::rename(&part, &base).await {
                Ok(()) => Ok(base),
                Err(e) => {
                    let _ = tokio::fs::remove_file(&part).await;
                    Err(e.to_string())
                }
            }
        }
        Err(msg) => {
            let _ = tokio::fs::remove_file(&part).await;
            Err(msg)
        }
    }
}

async fn download_contents(
    ws: &mut ClientWs,
    part: &Path,
    size: u64,
    expected: &str,
    id: u64,
    ev: &Sender<MirrorEvent>,
    wake: &Arc<dyn Fn() + Send + Sync>,
) -> Result<(), String> {
    let mut file = tokio::fs::File::create(part).await.map_err(|e| e.to_string())?;
    let mut hash = Sha256::new();
    let mut got = 0u64;
    loop {
        let msg = match tokio::time::timeout(Duration::from_secs(30), ws.next()).await {
            Ok(Some(Ok(msg))) => msg,
            Ok(Some(Err(e))) => return Err(e.to_string()),
            Ok(None) => return Err("передача с основного сервера оборвалась".into()),
            Err(_) => return Err("таймаут приёма файла с основного сервера".into()),
        };
        match msg {
            Message::Binary(bytes) => {
                if bytes.len() as u64 > size.saturating_sub(got) {
                    return Err("основной сервер передал больше объявленного размера".into());
                }
                file.write_all(&bytes).await.map_err(|e| e.to_string())?;
                hash.update(&bytes);
                got += bytes.len() as u64;
                let _ = ev.send(MirrorEvent::Progress { id, sent: got, total: size });
                wake();
            }
            Message::Text(text) => match serde_json::from_str::<S2C>(text.as_str()) {
                Ok(S2C::DownloadEnd { sha256 }) => {
                    if got != size || sha256 != expected {
                        return Err("размер или SHA-256 принятого файла не совпал".into());
                    }
                    if hex_digest(hash.finalize()) != expected {
                        return Err("SHA-256 содержимого не совпал".into());
                    }
                    file.flush().await.map_err(|e| e.to_string())?;
                    return Ok(());
                }
                Ok(S2C::DownloadErr { msg }) => return Err(msg),
                _ => return Err("неожиданное сообщение во время приёма файла".into()),
            },
            Message::Close(_) => return Err("основной сервер закрыл передачу".into()),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filename_sanitizer_rejects_windows_forbidden_characters() {
        assert_eq!(safe_name("report:2026/11\\final?.pdf"), "report_2026_11_final_.pdf");
        assert_eq!(safe_name("  .   "), "file");
        assert_eq!(safe_name("\n\t"), "__");
        assert_eq!(safe_name("  "), "file");
        assert_eq!(safe_name("Доклад.pptx"), "Доклад.pptx");
    }

    #[test]
    fn thumbnail_frames_reject_incomplete_headers() {
        for len in 0..12 {
            assert!(parse_thumb(&vec![0u8; len]).is_none(), "len={len}");
        }
        let mut header = vec![0u8; 12];
        header[..8].copy_from_slice(&u64::MAX.to_le_bytes());
        header[8..12].copy_from_slice(&42u32.to_le_bytes());
        assert_eq!(parse_thumb(&header), Some((u64::MAX, 42, &b""[..])));
    }

    #[test]
    fn image_decoder_rejects_garbage_and_reads_png() {
        assert!(decode_image(b"not an image").is_none());
        let img = image::DynamicImage::new_rgba8(3, 2);
        let mut bytes = std::io::Cursor::new(Vec::new());
        img.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        let decoded = decode_image(&bytes.into_inner()).unwrap();
        assert_eq!(decoded.size, [3, 2]);
    }

    #[test]
    fn thumb_frame_roundtrip() {
        let Message::Binary(b) = thumb_frame(0x0102_0304_0506_0708, 41, b"jpeg") else { panic!("ожидался бинарный кадр") };
        assert_eq!(parse_thumb(&b), Some((0x0102_0304_0506_0708, 41, &b"jpeg"[..])));
        assert_eq!(parse_thumb(&b[..11]), None);
    }
}

#[cfg(test)]
#[path = "net_loopback_tests.rs"]
mod loopback_tests;

// Тестовый канал клиента в памяти — без сокета и потока (в release не компилируется).
#[cfg(test)]
pub(crate) fn mock_client_for_tests() -> (ClientHandle, tmpsc::UnboundedReceiver<CliReq>) {
    let (tx, rx) = tmpsc::unbounded_channel();
    (ClientHandle { tx: ClientTx::Unbounded(tx) }, rx)
}

#[cfg(test)]
pub(crate) fn mock_bounded_client_for_tests(capacity: usize) -> (ClientHandle, tmpsc::Receiver<CliReq>) {
    let (tx, rx) = tmpsc::channel(capacity);
    (ClientHandle { tx: ClientTx::Bounded(tx) }, rx)
}

#[cfg(test)]
pub(crate) fn mock_mirror_for_tests() -> (MirrorHandle, tmpsc::Receiver<MirrorRequest>) {
    let (tx, rx) = tmpsc::channel(4);
    (MirrorHandle { tx }, rx)
}

#[cfg(test)]
pub(crate) fn mock_server_for_tests() -> ServerHandle {
    let (state_tx, _) = watch::channel(String::new());
    let (health_tx, _) = watch::channel(String::new());
    let (thumbs_tx, _) = watch::channel(Thumbs::default());
    let (stop_tx, _) = oneshot::channel();
    ServerHandle { state_tx, health_tx: Arc::new(health_tx), thumbs_tx, _stop: stop_tx }
}
