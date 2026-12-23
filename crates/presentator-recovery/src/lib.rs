//! Долговременное желаемое состояние активного мероприятия Fleet.
//!
//! В файл попадает только то, что переживает перезапуск Controller: материал,
//! участники, сохранённые show_id, режимы, цель и намерение завершения.
//! Фактические статусы, сессии, COM/HWND, pending/inflight и полномочия
//! председателя здесь не хранятся и должны быть получены заново.

use presentator_core::material::{DisplayMode, FileMeta, MaterialKind, ShowPosition, LOCAL_TARGET};
use presentator_storage::ports::FileLockProvider;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const STATE_FILE_NAME: &str = "fleet_active_show.json";
pub const STATE_VERSION: u32 = 1;
pub const MAX_STATE_BYTES: u64 = 64 * 1024;
const SAVE_DEBOUNCE: Duration = Duration::from_millis(700);
/// Даже при непрерывной навигации состояние должно попасть на диск не позже.
const SAVE_MAX_DELAY: Duration = Duration::from_secs(2);
const SAVE_RETRY: Duration = Duration::from_millis(1000);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SavedPhase {
    Active,
    Closing,
    /// Мероприятие завершено, но остались незакрытые прежние runtime.
    /// Восстановление не открывает показ заново: только закрывает известные
    /// show_id после повторной авторизации Agent.
    Cleanup,
    Completed
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedMaterial {
    pub sha256: String,
    pub size: u64,
    pub name: String,
    pub kind: MaterialKind,
    /// Локальный источник Controller, если он ещё известен. Не является
    /// доказательством идентичности: при восстановлении проверяется SHA-256.
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub item_id: Option<u64>
}

impl SavedMaterial {
    pub fn file_meta(&self) -> FileMeta {
        FileMeta {
            sha256: self.sha256.clone(),
            size: self.size,
            name: self.name.clone()
        }
    }

    pub fn source_path(&self) -> Option<PathBuf> {
        self.source.as_ref().map(PathBuf::from)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedParticipant {
    pub agent_id: String,
    pub show_id: u64,
    #[serde(deserialize_with = "presentator_core::material::deserialize_saved_display_mode")]
    pub display_mode: DisplayMode,
    #[serde(default)]
    pub locally_closed: bool,
    /// Желаемое состояние звука видео. `None` у старых сохранений и
    /// не-видео материалов; не является подтверждением текущего mute.
    #[serde(default)]
    pub muted: Option<bool>
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedRetired {
    pub agent_id: String,
    pub show_id: u64,
    pub material: SavedMaterial
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedActiveShow {
    pub version: u32,
    pub phase: SavedPhase,
    pub group_id: u64,
    pub material: SavedMaterial,
    /// `Some` для PowerPoint/PDF, `None` для одиночного изображения.
    #[serde(default)]
    pub position: Option<u32>,
    #[serde(default)]
    pub single: bool,
    #[serde(default)]
    pub total: Option<u32>,
    /// 6.7.4: сохранённый целевой шаг анимации. Отсутствие поля не означает 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub click_index: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub click_count: Option<i32>,
    pub participants: Vec<SavedParticipant>,
    #[serde(default)]
    pub retired: Vec<SavedRetired>,
    #[serde(default)]
    pub started_at_unix_ms: Option<u64>,
    pub saved_at_unix_ms: u64,
    /// Информационное назначение председателя. Действующие полномочия,
    /// authority_epoch и ack здесь отсутствуют.
    #[serde(default)]
    pub chairman_appointment: Option<String>
}

impl SavedActiveShow {
    pub fn completed(saved_at_unix_ms: u64) -> Self {
        Self {
            version: STATE_VERSION,
            phase: SavedPhase::Completed,
            group_id: 0,
            material: SavedMaterial {
                sha256: String::new(),
                size: 0,
                name: String::new(),
                kind: MaterialKind::PowerPoint,
                source: None,
                item_id: None
            },
            position: None,
            single: false,
            total: None,
            click_index: None,
            click_count: None,
            participants: Vec::new(),
            retired: Vec::new(),
            started_at_unix_ms: None,
            saved_at_unix_ms: saved_at_unix_ms.max(1),
            chairman_appointment: None
        }
    }

    pub fn show_position(&self) -> ShowPosition {
        if self.single {
            ShowPosition::Single
        } else {
            self.position
                .map(ShowPosition::Indexed)
                .unwrap_or(ShowPosition::NotApplicable)
        }
    }

    pub fn is_closing(&self) -> bool {
        self.phase == SavedPhase::Closing
    }

    pub fn is_cleanup(&self) -> bool {
        self.phase == SavedPhase::Cleanup
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.version != STATE_VERSION {
            return Err(format!(
                "несовместимая версия состояния: {} (поддерживается {STATE_VERSION})",
                self.version
            ));
        }
        if self.phase == SavedPhase::Completed {
            return Ok(());
        }
        if self.phase == SavedPhase::Cleanup {
            if self.group_id == 0 || !self.participants.is_empty() || self.retired.is_empty() {
                return Err("некорректная запись завершённого мероприятия".into());
            }
            if self.retired.len() > 64 || self.saved_at_unix_ms == 0 {
                return Err("некорректная запись завершённого мероприятия".into());
            }
            for retired in &self.retired {
                validate_agent_id(&retired.agent_id)?;
                if retired.agent_id == LOCAL_TARGET
                    || retired.show_id == 0
                {
                    return Err("недопустимая запись retired-показа".into());
                }
                validate_material(&retired.material)?;
            }
            return Ok(());
        }
        if self.group_id == 0 {
            return Err("нулевой идентификатор мероприятия".into());
        }
        validate_material(&self.material)?;
        if self.material.kind == MaterialKind::Video {
            // Видео не имеет номера слайда. Позиция времени не является целью
            // восстановления и в сохранении отсутствует.
            if self.position.is_some() || self.single || self.total.is_some() {
                return Err("видео не должно иметь слайдовой позиции".into());
            }
        } else if self.material.kind == MaterialKind::Image {
            if self.position.is_some() || !self.single {
                return Err("изображение должно иметь одиночную позицию".into());
            }
            if self.total.is_some_and(|total| total != 1) {
                return Err("у изображения не может быть несколько слайдов".into());
            }
        } else {
            if self.single || self.position.is_none() {
                return Err("для материала нужна абсолютная позиция".into());
            }
            if self.position == Some(0) {
                return Err("нулевая позиция недопустима".into());
            }
            if self
                .position
                .zip(self.total)
                .is_some_and(|(position, total)| position > total)
            {
                return Err("позиция больше количества слайдов".into());
            }
            if self.total == Some(0) {
                return Err("нулевое количество слайдов недопустимо".into());
            }
        }
        if self.click_index.is_some() && self.material.kind != MaterialKind::PowerPoint {
            return Err("шаг анимации допустим только для PowerPoint".into());
        }
        if self.click_index.is_some_and(|click| click < -2)
            || self.click_count.is_some_and(|count| count < 0)
            || self
                .click_index
                .zip(self.click_count)
                .is_some_and(|(click, count)| click > count)
        {
            return Err("недопустимый шаг анимации".into());
        }
        if (self.participants.is_empty() && self.retired.is_empty()) || self.participants.len() > 64 {
            return Err("недопустимое количество участников".into());
        }
        let mut ids = std::collections::HashSet::new();
        let mut local = 0usize;
        for participant in &self.participants {
            validate_agent_id(&participant.agent_id)?;
            if !ids.insert(participant.agent_id.as_str()) {
                return Err("повторяющийся AgentId в состоянии".into());
            }
            if participant.show_id == 0 {
                return Err("нулевой show_id участника".into());
            }
            if participant.agent_id == LOCAL_TARGET {
                local += 1;
                if participant.display_mode != DisplayMode::Native {
                    return Err("локальный Controller всегда Native".into());
                }
            }
            if !participant.display_mode.applies_to(Some(self.material.kind)) {
                return Err("движок участника не поддерживает этот материал".into());
            }
            if self.material.kind == MaterialKind::Video
                && participant.display_mode != DisplayMode::Native
            {
                return Err("видео использует только Native runtime".into());
            }
        }
        if local > 1 {
            return Err("локальный Controller указан несколько раз".into());
        }
        if self.retired.len() > 64 {
            return Err("слишком много незакрытых retired-показов".into());
        }
        for retired in &self.retired {
            validate_agent_id(&retired.agent_id)?;
            if retired.agent_id == LOCAL_TARGET
                || retired.show_id == 0
            {
                return Err("недопустимая запись retired-показа".into());
            }
            if self.participants.iter().any(|participant| {
                participant.agent_id == retired.agent_id
                    && participant.show_id == retired.show_id
            }) {
                return Err("retired-показ совпадает с активным runtime".into());
            }
            validate_material(&retired.material)?;
        }
        if self.saved_at_unix_ms == 0 {
            return Err("нулевое время сохранения".into());
        }
        if self
            .started_at_unix_ms
            .is_some_and(|started| started > self.saved_at_unix_ms.saturating_add(86_400_000))
        {
            return Err("время начала мероприятия неправдоподобно".into());
        }
        Ok(())
    }
}

fn validate_material(material: &SavedMaterial) -> Result<(), String> {
    if material.sha256.len() != 64
        || !material.sha256.chars().all(|c| c.is_ascii_hexdigit())
    {
        return Err("некорректный SHA-256 материала".into());
    }
    if material.size == 0 {
        return Err("нулевой размер материала".into());
    }
    if material.name.is_empty() || material.name.len() > 1024 || material.name.contains('\0') {
        return Err("некорректное имя материала".into());
    }
    if MaterialKind::from_name(&material.name) != Some(material.kind) {
        return Err("тип материала не соответствует расширению".into());
    }
    if !matches!(
        material.kind,
        MaterialKind::PowerPoint | MaterialKind::Pdf | MaterialKind::Image | MaterialKind::Video
    ) {
        return Err("этот формат не поддерживается удалённой группой".into());
    }
    if material
        .source
        .as_ref()
        .is_some_and(|source| source.len() > 4096 || source.contains('\0'))
    {
        return Err("некорректный путь источника".into());
    }
    Ok(())
}

fn validate_agent_id(agent_id: &str) -> Result<(), String> {
    if agent_id.is_empty() || agent_id.len() > 256 || agent_id.contains('\0') {
        return Err("некорректный AgentId".into());
    }
    Ok(())
}

#[derive(Clone, Debug)]
pub enum LoadOutcome {
    Missing,
    Loaded(Box<SavedActiveShow>),
    Completed,
    Unsupported(u32),
    Invalid(String)
}

pub fn state_path_for(dir: &Path) -> PathBuf {
    dir.join(STATE_FILE_NAME)
}

pub fn load(path: &Path) -> LoadOutcome {
    let metadata = match std::fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return LoadOutcome::Missing,
        Err(error) => return LoadOutcome::Invalid(format!("не удалось прочитать состояние: {error}"))
    };
    if metadata.len() > MAX_STATE_BYTES {
        return LoadOutcome::Invalid(format!(
            "файл состояния больше {} КиБ",
            MAX_STATE_BYTES / 1024
        ));
    }
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) => return LoadOutcome::Invalid(format!("не удалось прочитать состояние: {error}"))
    };
    if bytes.len() as u64 > MAX_STATE_BYTES {
        return LoadOutcome::Invalid("файл состояния вырос во время чтения".into());
    }
    let saved: SavedActiveShow = match serde_json::from_slice(&bytes) {
        Ok(saved) => saved,
        Err(error) => return LoadOutcome::Invalid(format!("повреждённый файл состояния: {error}"))
    };
    if saved.version != STATE_VERSION {
        return LoadOutcome::Unsupported(saved.version);
    }
    if let Err(error) = saved.validate() {
        return LoadOutcome::Invalid(error);
    }
    if saved.phase == SavedPhase::Completed {
        return LoadOutcome::Completed;
    }
    LoadOutcome::Loaded(Box::new(saved))
}

pub fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis().min(u128::from(u64::MAX)) as u64)
        .unwrap_or(1)
        .max(1)
}

#[derive(Clone, Debug)]
struct SaveResult {
    seq: u64,
    saved_at: u64,
    result: Result<(), String>
}

#[derive(Default)]
struct WriteGate {
    last_seq: u64
}

fn write_durable_unlocked(
    path: &Path,
    bytes: &[u8]
) -> Result<u64, String> {
    if bytes.len() as u64 > MAX_STATE_BYTES {
        return Err("состояние превышает допустимый размер".into());
    }
    let parent = path
        .parent()
        .ok_or_else(|| "у состояния нет каталога".to_string())?;
    std::fs::create_dir_all(parent)
        .map_err(|error| format!("не удалось подготовить каталог состояния: {error}"))?;
    static NONCE: AtomicU64 = AtomicU64::new(1);
    let nonce = NONCE.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_extension(format!(
        "json.{}.{}.{}.tmp",
        std::process::id(),
        now_unix_ms(),
        nonce
    ));
    let write = (|| -> std::io::Result<()> {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&tmp, path)
    })();
    if let Err(error) = write {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("не удалось сохранить состояние: {error}"));
    }
    Ok(now_unix_ms())
}

fn write_durable(
    path: &Path,
    seq: u64,
    bytes: &[u8],
    gate: &Arc<Mutex<WriteGate>>
) -> Result<u64, String> {
    let mut gate = gate.lock().unwrap_or_else(|error| error.into_inner());
    if seq < gate.last_seq {
        return Ok(0);
    }
    let saved_at = write_durable_unlocked(path, bytes)?;
    gate.last_seq = seq;
    Ok(saved_at)
}

pub struct ActiveShowStore {
    path: PathBuf,
    writer_lock: bool,
    tx: Option<SyncSender<(u64, Vec<u8>)>>,
    results: Receiver<SaveResult>,
    gate: Arc<Mutex<WriteGate>>,
    next_seq: u64,
    pending: Option<(u64, Vec<u8>)>,
    pending_content: Option<Vec<u8>>,
    pending_since: Option<Instant>,
    pending_deadline: Option<Instant>,
    in_flight: Option<(u64, Vec<u8>)>,
    in_flight_content: Option<Vec<u8>>,
    last_written: Option<Vec<u8>>,
    last_content: Option<Vec<u8>>,
    ignore_results_before: u64,
    last_saved_at: Option<u64>,
    last_error: Option<String>,
    write_disabled: Option<String>,
    tracking: bool
}

impl ActiveShowStore {
    /// Store без writer lock: runtime может работать, но восстановление
    /// отключено. Используется Agent и тестовой средой без файлового профиля.
    pub fn disabled(reason: &str) -> Self {
        let (_results_tx, results) = std::sync::mpsc::channel();
        Self {
            path: PathBuf::new(),
            writer_lock: false,
            tx: None,
            results,
            gate: Arc::new(Mutex::new(WriteGate::default())),
            next_seq: 0,
            pending: None,
            pending_content: None,
            pending_since: None,
            pending_deadline: None,
            in_flight: None,
            in_flight_content: None,
            last_written: None,
            last_content: None,
            ignore_results_before: 0,
            last_saved_at: None,
            last_error: Some(reason.into()),
            write_disabled: Some(reason.into()),
            tracking: false
        }
    }

    #[cfg(test)]
    pub fn inert() -> Self {
        let mut store = Self::disabled("состояние восстановления отключено");
        // Inert-режим тестов не должен показывать ошибку: это не отказ записи,
        // а отсутствие инициализированного профиля.
        store.last_error = None;
        store.write_disabled = None;
        store
    }

    pub fn open(path: PathBuf, locks: Arc<dyn FileLockProvider>) -> Self {
        let gate = Arc::new(Mutex::new(WriteGate::default()));
        let (results_tx, results) = std::sync::mpsc::channel();
        let (tx, rx) = sync_channel::<(u64, Vec<u8>)>(1);
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let worker_path = path.clone();
        let worker_gate = gate.clone();
        let worker = std::thread::Builder::new()
            .name("fleet-active-show-save".into())
            .spawn(move || {
                // Windows mutex захватывается и освобождается одним writer-потоком.
                // Guard не переносится между потоками и не требует Send/Sync.
                match locks.acquire_with(&worker_path, Duration::ZERO) {
                    Ok(writer_lock) => {
                        if ready_tx.send(Ok(())).is_err() {
                            return;
                        }
                        let _writer_lock = writer_lock;
                        while let Ok((seq, bytes)) = rx.recv() {
                            let result = write_durable(&worker_path, seq, &bytes, &worker_gate);
                            let saved_at = result.as_ref().copied().unwrap_or(0);
                            let result = result.map(|_| ());
                            let _ = results_tx.send(SaveResult { seq, saved_at, result });
                        }
                    }
                    Err(error) => {
                        let _ = ready_tx.send(Err(error));
                    }
                }
            });
        let mut write_disabled = None;
        let tx = match worker {
            Err(error) => {
                write_disabled = Some(format!("worker сохранения не запущен: {error}"));
                None
            }
            Ok(_) => match ready_rx.recv() {
                Ok(Ok(())) => Some(tx),
                Ok(Err(error)) => {
                    write_disabled = Some(format!("запись состояния отключена: {error}"));
                    None
                }
                Err(error) => {
                    write_disabled = Some(format!("worker сохранения не подтвердил writer lock: {error}"));
                    None
                }
            },
        };
        let writer_lock = tx.is_some();
        Self {
            path,
            writer_lock,
            tx,
            results,
            gate,
            next_seq: 0,
            pending: None,
            pending_content: None,
            pending_since: None,
            pending_deadline: None,
            in_flight: None,
            in_flight_content: None,
            last_written: None,
            last_content: None,
            ignore_results_before: 0,
            last_saved_at: None,
            last_error: write_disabled.clone(),
            write_disabled,
            tracking: false
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn tracking(&self) -> bool {
        self.tracking
    }

    pub fn last_saved_at(&self) -> Option<u64> {
        self.last_saved_at
    }

    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref().or(self.write_disabled.as_deref())
    }

    pub fn write_disabled(&self) -> bool {
        self.write_disabled.is_some() || self.tx.is_none()
    }

    /// Отменить ещё не начатую фоновую запись, не меняя основной файл.
    pub fn cancel_pending(&mut self) {
        self.pending = None;
        self.pending_content = None;
        self.pending_since = None;
        self.pending_deadline = None;
    }

    fn next_seq(&mut self) -> u64 {
        self.next_seq = self.next_seq.saturating_add(1).max(1);
        self.next_seq
    }

    fn serialize(&self, state: &SavedActiveShow) -> Result<Vec<u8>, String> {
        state.validate()?;
        let bytes = serde_json::to_vec(state)
            .map_err(|error| format!("не удалось сериализовать состояние: {error}"))?;
        if bytes.len() as u64 > MAX_STATE_BYTES {
            return Err("состояние превышает допустимый размер".into());
        }
        Ok(bytes)
    }

    fn content_bytes(&self, state: &SavedActiveShow) -> Result<Vec<u8>, String> {
        let mut content = state.clone();
        // Время сохранения не является содержательным изменением и не должно
        // бесконечно откладывать запись. Подставляем валидную метку, чтобы
        // content-ключ не зависел от момента снимка.
        content.saved_at_unix_ms = content.started_at_unix_ms.unwrap_or(1).max(1);
        self.serialize(&content)
    }

    /// Обычное изменение: последняя позиция сохраняется с задержкой. Повтор
    /// того же содержимого не переносит deadline; при непрерывной навигации
    /// действует жёсткий предел SAVE_MAX_DELAY.
    pub fn request(&mut self, state: &SavedActiveShow) -> Result<(), String> {
        self.tracking = true;
        let content = self.content_bytes(state)?;
        if self.pending_content.as_ref() == Some(&content) {
            return Ok(());
        }
        if self.last_content.as_ref() == Some(&content) && self.in_flight.is_none() {
            // Состояние уже на диске, а более новое ещё не отправлено.
            self.cancel_pending();
            return Ok(());
        }
        let bytes = self.serialize(state)?;
        let now = Instant::now();
        let first = self.pending_since.unwrap_or(now);
        if self.pending.is_none() {
            self.pending_since = Some(now);
        }
        self.pending = Some((self.next_seq(), bytes));
        self.pending_content = Some(content);
        let debounce = now + SAVE_DEBOUNCE;
        let max_deadline = first + SAVE_MAX_DELAY;
        self.pending_deadline = Some(
            self.pending_deadline
                .map_or(debounce, |deadline| deadline.min(debounce))
                .min(max_deadline)
        );
        Ok(())
    }

    /// Критическое изменение жизненного цикла: запись выполняется до отправки
    /// Open/Close. Успех означает, что байты уже на диске.
    pub fn request_critical(&mut self, state: &SavedActiveShow) -> Result<(), String> {
        self.tracking = true;
        let bytes = self.serialize(state)?;
        let content = self.content_bytes(state)?;
        if self.write_disabled() {
            let error = self
                .last_error()
                .unwrap_or("запись состояния недоступна")
                .to_string();
            return Err(error);
        }
        let seq = self.next_seq();
        match write_durable(&self.path, seq, &bytes, &self.gate) {
            Ok(saved_at) => {
                self.last_written = Some(bytes);
                self.last_content = Some(content);
                self.last_saved_at = Some(saved_at);
                self.last_error = None;
                self.pending = None;
                self.pending_content = None;
                self.pending_since = None;
                self.pending_deadline = None;
                // Запись с меньшим seq уже не актуальна: её результат не
                // должен перезаписать last_content и заблокировать tick.
                self.ignore_results_before = seq;
                self.in_flight = None;
                self.in_flight_content = None;
                Ok(())
            }
            Err(error) => {
                self.last_error = Some(error.clone());
                self.pending = Some((seq, bytes));
                self.pending_content = Some(content);
                self.pending_since = Some(Instant::now());
                self.pending_deadline = Some(Instant::now() + SAVE_RETRY);
                Err(error)
            }
        }
    }

    pub fn tick(&mut self, now: Instant) {
        while let Ok(result) = self.results.try_recv() {
            if result.seq <= self.ignore_results_before {
                // Результат записи, инвалидированной критическим сохранением
                // или подтверждённым completed.
                continue;
            }
            let matching = self.in_flight.as_ref().is_some_and(|(seq, _)| *seq == result.seq);
            if matching {
                if let Some((_, bytes)) = self.in_flight.take() {
                    let content = self.in_flight_content.take();
                    if result.result.is_ok() {
                        // Если уже есть более новое неотправленное состояние,
                        // диск вскоре будет содержать его, а не этот результат.
                        if self.pending.is_none() {
                            self.last_written = Some(bytes);
                            self.last_content = content;
                        }
                    } else if self.pending.is_none() {
                        self.pending = Some((result.seq, bytes));
                        self.pending_content = content;
                        self.pending_since = Some(now);
                        self.pending_deadline = Some(now + SAVE_RETRY);
                    }
                }
            }
            match result.result {
                Ok(()) => {
                    self.last_saved_at = Some(result.saved_at.max(1));
                    self.last_error = None;
                }
                Err(error) => {
                    self.last_error = Some(error);
                }
            }
        }
        if self.write_disabled() || self.in_flight.is_some() {
            return;
        }
        if self.pending_deadline.is_some_and(|deadline| now < deadline) {
            return;
        }
        let Some((seq, bytes)) = self.pending.take() else { return };
        let Some(tx) = self.tx.as_ref() else {
            self.pending = Some((seq, bytes));
            return;
        };
        let content = self.pending_content.take();
        match tx.try_send((seq, bytes.clone())) {
            Ok(()) => {
                self.in_flight = Some((seq, bytes));
                self.in_flight_content = content;
                self.pending_since = None;
                self.pending_deadline = None;
            }
            Err(TrySendError::Full(_)) => {
                self.pending = Some((seq, bytes));
                self.pending_content = content;
                self.pending_deadline = Some(now + Duration::from_millis(100));
            }
            Err(TrySendError::Disconnected(_)) => {
                self.write_disabled = Some("worker сохранения состояния остановлен".into());
                self.last_error = self.write_disabled.clone();
                self.pending = Some((seq, bytes));
                self.pending_content = content;
            }
        }
    }

    /// Дождаться/записать последнее состояние при штатном завершении.
    pub fn flush(&mut self, state: Option<&SavedActiveShow>) -> Result<(), String> {
        if let Some(state) = state {
            return self.request_critical(state);
        }
        if let Some((seq, bytes)) = self.pending.take() {
            let content = self.pending_content.take();
            if !self.write_disabled() {
                if let Ok(saved_at) = write_durable(&self.path, seq, &bytes, &self.gate) {
                    self.last_saved_at = Some(saved_at);
                    self.last_written = Some(bytes);
                    self.last_content = content;
                    self.last_error = None;
                    self.ignore_results_before = seq;
                    self.in_flight = None;
                    self.in_flight_content = None;
                }
            }
            self.pending_since = None;
            self.pending_deadline = None;
        }
        self.last_error.clone().map_or(Ok(()), Err)
    }

    /// После подтверждённого завершения состояние удаляется. Если удалить файл
    /// нельзя, пишется безопасная запись Completed, которая не воскрешает показ.
    pub fn clear_completed(&mut self) -> Result<(), String> {
        if !self.writer_lock {
            let error = self
                .last_error()
                .unwrap_or("нет владения writer lock для очистки состояния")
                .to_string();
            self.last_error = Some(error.clone());
            return Err(error);
        }
        let state = SavedActiveShow::completed(now_unix_ms());
        let bytes = self.serialize(&state)?;
        let seq = self.next_seq();
        // Инвалидируем все старые записи до удаления/Completed. Worker,
        // получивший старый seq, увидит gate и не изменит файл.
        self.ignore_results_before = seq;
        self.pending = None;
        self.pending_content = None;
        self.pending_since = None;
        self.pending_deadline = None;
        self.in_flight = None;
        self.in_flight_content = None;

        let mut gate = self.gate.lock().unwrap_or_else(|error| error.into_inner());
        gate.last_seq = seq;
        let removed = match std::fs::remove_file(&self.path) {
            Ok(()) => true,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => true,
            Err(_) => false
        };
        if !removed {
            match write_durable_unlocked(&self.path, &bytes) {
                Ok(saved_at) => {
                    // gate.last_seq уже равен seq; Completed защищает от
                    // восстановления Active даже при позднем worker.
                    self.last_saved_at = Some(saved_at);
                    self.last_written = Some(bytes);
                    self.last_content = None;
                    self.last_error = None;
                    self.tracking = false;
                    return Ok(());
                }
                Err(error) => {
                    self.last_error = Some(error.clone());
                    return Err(error);
                }
            }
        }
        self.last_written = None;
        self.last_saved_at = None;
        self.last_content = None;
        self.last_error = None;
        self.tracking = false;
        Ok(())
    }
}

impl Drop for ActiveShowStore {
    fn drop(&mut self) {
        // Канал закрывается, worker завершает текущую запись и выходит.
        self.tx = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn locks() -> Arc<dyn FileLockProvider> {
        Arc::new(presentator_platform_windows::WindowsFileLockProvider)
    }

    fn dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "presentator_recovery_{tag}_{}_{}",
            std::process::id(),
            now_unix_ms()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn material() -> SavedMaterial {
        SavedMaterial {
            sha256: "a".repeat(64),
            size: 42,
            name: "deck.pptx".into(),
            kind: MaterialKind::PowerPoint,
            source: Some("C:\\deck.pptx".into()),
            item_id: Some(7)
        }
    }

    fn state() -> SavedActiveShow {
        SavedActiveShow {
            version: STATE_VERSION,
            phase: SavedPhase::Active,
            group_id: 10,
            material: material(),
            position: Some(3),
            single: false,
            total: Some(10),
            click_index: None,
            click_count: None,
            participants: vec![
                SavedParticipant {
                    agent_id: "agent-a".into(),
                    show_id: 20,
                    display_mode: DisplayMode::Native,
                    locally_closed: false,
                    muted: None
                },
                SavedParticipant {
                    agent_id: LOCAL_TARGET.into(),
                    show_id: 21,
                    display_mode: DisplayMode::Native,
                    locally_closed: false,
                    muted: None
                }
            ],
            retired: vec![SavedRetired {
                agent_id: "agent-b".into(),
                show_id: 22,
                material: material()
            }],
            started_at_unix_ms: Some(now_unix_ms().saturating_sub(10_000)),
            saved_at_unix_ms: now_unix_ms(),
            chairman_appointment: Some("agent-a".into())
        }
    }

    #[test]
    fn state_roundtrip_and_validation() {
        let state = state();
        state.validate().unwrap();
        let text = serde_json::to_vec(&state).unwrap();
        assert!(text.len() as u64 <= MAX_STATE_BYTES);
        let parsed: SavedActiveShow = serde_json::from_slice(&text).unwrap();
        assert_eq!(parsed, state);
        assert_eq!(parsed.show_position(), ShowPosition::Indexed(3));
        assert_eq!(parsed.material.file_meta().sha256, "a".repeat(64));
    }

    #[test]
    fn corrupt_and_unsupported_files_are_rejected_without_partial_primary() {
        let dir = dir("corrupt");
        let path = state_path_for(&dir);
        std::fs::write(&path, b"{not json").unwrap();
        assert!(matches!(load(&path), LoadOutcome::Invalid(_)));
        let mut value = serde_json::to_value(state()).unwrap();
        value["version"] = serde_json::json!(99);
        std::fs::write(&path, serde_json::to_vec(&value).unwrap()).unwrap();
        assert!(matches!(load(&path), LoadOutcome::Unsupported(99)));
        // Хвост временного файла не влияет на основной файл.
        std::fs::write(path.with_extension("json.123.456.tmp"), b"partial").unwrap();
        let text = serde_json::to_vec(&state()).unwrap();
        std::fs::write(&path, &text).unwrap();
        let loaded = load(&path);
        assert!(matches!(loaded, LoadOutcome::Loaded(_)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn oversized_or_failed_write_keeps_previous_state() {
        let dir = dir("oversized");
        let path = state_path_for(&dir);
        let first = serde_json::to_vec(&state()).unwrap();
        let gate = Arc::new(Mutex::new(WriteGate::default()));
        write_durable(&path, 1, &first, &gate).unwrap();
        let oversized = vec![b'x'; (MAX_STATE_BYTES + 1) as usize];
        assert!(write_durable(&path, 2, &oversized, &gate).is_err());
        match load(&path) {
            LoadOutcome::Loaded(saved) => assert_eq!(saved.position, Some(3)),
            other => panic!("прежнее состояние должно сохраниться: {other:?}")
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn request_compares_content_and_does_not_extend_deadline() {
        let mut store = ActiveShowStore::inert();
        let mut value = state();
        store.request(&value).unwrap();
        let first_seq = store.pending.as_ref().unwrap().0;
        let first_deadline = store.pending_deadline.unwrap();
        let first_since = store.pending_since.unwrap();
        value.saved_at_unix_ms = value.saved_at_unix_ms.saturating_add(60_000);
        store.request(&value).unwrap();
        assert_eq!(store.pending.as_ref().unwrap().0, first_seq);
        assert_eq!(store.pending_deadline, Some(first_deadline));
        for step in 0..6 {
            std::thread::sleep(Duration::from_millis(80));
            value.position = Some(4 + step);
            store.request(&value).unwrap();
            assert!(
                store.pending_deadline.unwrap() <= first_since + SAVE_MAX_DELAY,
                "непрерывная навигация не должна откладывать запись бесконечно"
            );
        }
        assert!(store.pending.as_ref().unwrap().0 > first_seq);
    }

    #[test]
    fn completed_clear_blocks_late_worker_write_and_requires_lock() {
        let dir = dir("clear");
        let path = state_path_for(&dir);
        let mut store = ActiveShowStore::open(path.clone(), locks());
        let active = state();
        store.request_critical(&active).unwrap();
        let active_bytes = serde_json::to_vec(&active).unwrap();
        store.clear_completed().unwrap();
        assert!(!matches!(load(&path), LoadOutcome::Loaded(_)));
        // Поздний worker со старым seq не должен вернуть Active.
        assert_eq!(
            write_durable(&path, 1, &active_bytes, &store.gate).unwrap(),
            0
        );
        assert!(!matches!(load(&path), LoadOutcome::Loaded(_)));
        assert!(ActiveShowStore::inert().clear_completed().is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn animation_step_roundtrip_and_old_state_defaults_to_absent() {
        let mut value = state();
        value.click_index = Some(2);
        value.click_count = Some(3);
        let text = serde_json::to_vec(&value).unwrap();
        let parsed: SavedActiveShow = serde_json::from_slice(&text).unwrap();
        assert_eq!(parsed.click_index, Some(2));
        assert_eq!(parsed.click_count, Some(3));
        let mut legacy = serde_json::to_value(&value).unwrap();
        let object = legacy.as_object_mut().unwrap();
        object.remove("click_index");
        object.remove("click_count");
        let parsed: SavedActiveShow = serde_json::from_value(legacy).unwrap();
        assert_eq!(parsed.click_index, None, "старый файл не выдаёт шаг за 0");
        assert_eq!(parsed.click_count, None);
        let mut bad = value.clone();
        bad.material.kind = MaterialKind::Pdf;
        bad.material.name = "deck.pdf".into();
        assert!(bad.validate().is_err());
    }

    #[test]
    fn debounced_store_writes_latest_state() {
        let dir = dir("debounce");
        let path = state_path_for(&dir);
        let mut store = ActiveShowStore::open(path.clone(), locks());
        let mut value = state();
        store.request(&value).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        while store.last_saved_at().is_none() && Instant::now() < deadline {
            store.tick(Instant::now());
            std::thread::sleep(Duration::from_millis(30));
        }
        assert!(store.last_saved_at().is_some(), "фоновая запись не завершилась");
        match load(&path) {
            LoadOutcome::Loaded(saved) => assert_eq!(saved.position, Some(3)),
            other => panic!("ожидалось сохранённое состояние: {other:?}")
        }
        value.position = Some(5);
        store.request(&value).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            store.tick(Instant::now());
            if let LoadOutcome::Loaded(saved) = load(&path) {
                if saved.position == Some(5) {
                    break;
                }
            }
            assert!(Instant::now() < deadline, "последняя позиция не сохранена");
            std::thread::sleep(Duration::from_millis(30));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn profile_directories_keep_state_isolated() {
        let root = dir("profiles");
        let a_dir = root.join("profiles").join("lab-a");
        let b_dir = root.join("profiles").join("lab-b");
        std::fs::create_dir_all(&a_dir).unwrap();
        std::fs::create_dir_all(&b_dir).unwrap();
        let a = state_path_for(&a_dir);
        let b = state_path_for(&b_dir);
        assert_ne!(a, b);
        write_durable(
            &a,
            1,
            &serde_json::to_vec(&state()).unwrap(),
            &Arc::new(Mutex::new(WriteGate::default()))
        )
        .unwrap();
        assert!(matches!(load(&b), LoadOutcome::Missing));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn completed_record_does_not_look_active() {
        let dir = dir("completed");
        let path = state_path_for(&dir);
        std::fs::write(&path, serde_json::to_vec(&SavedActiveShow::completed(now_unix_ms())).unwrap())
            .unwrap();
        assert!(matches!(load(&path), LoadOutcome::Completed));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn closing_retired_obligations_do_not_require_active_participants() {
        let mut closing = state();
        closing.phase = SavedPhase::Closing;
        closing.participants.clear();
        assert!(closing.validate().is_ok());
        closing.retired.clear();
        assert!(closing.validate().is_err());
    }

    #[test]
    fn invalid_material_and_participants_are_rejected() {
        let mut bad = state();
        bad.material.sha256 = "xyz".into();
        assert!(bad.validate().is_err());
        let mut bad = state();
        bad.position = Some(99);
        assert!(bad.validate().is_err());
        let mut bad = state();
        bad.participants.push(bad.participants[0].clone());
        assert!(bad.validate().is_err());
        let mut bad = state();
        bad.material.kind = MaterialKind::Pdf;
        bad.material.name = "deck.pptx".into();
        assert!(bad.validate().is_err());
        let mut bad = state();
        bad.material.kind = MaterialKind::Pdf;
        bad.material.name = "deck.pdf".into();
        bad.participants[0].display_mode = DisplayMode::Pse;
        assert!(bad.validate().is_err());
    }

    #[test]
    fn video_recovery_has_no_slide_position_and_keeps_desired_mute() {
        let mut video = state();
        video.material.sha256 = "c".repeat(64);
        video.material.name = "clip.mp4".into();
        video.material.kind = MaterialKind::Video;
        video.position = None;
        video.single = false;
        video.total = None;
        video.participants[0].display_mode = DisplayMode::Native;
        video.participants[0].muted = Some(true);
        video.retired.clear();
        video.validate().unwrap();
        assert_eq!(video.show_position(), ShowPosition::NotApplicable);
        let text = serde_json::to_vec(&video).unwrap();
        let parsed: SavedActiveShow = serde_json::from_slice(&text).unwrap();
        assert_eq!(parsed.participants[0].muted, Some(true));
        assert_eq!(parsed.show_position(), ShowPosition::NotApplicable);

        let mut fake_position = video.clone();
        fake_position.position = Some(1);
        assert!(fake_position.validate().is_err());
        let mut single = video.clone();
        single.single = true;
        assert!(single.validate().is_err());
        let mut total = video.clone();
        total.total = Some(1);
        assert!(total.validate().is_err());
        let mut invalid_mode = video;
        invalid_mode.participants[0].display_mode = DisplayMode::Pse;
        assert!(invalid_mode.validate().is_err());
        // Старые сохранения без поля muted читаются как None.
        let legacy: SavedParticipant = serde_json::from_str(
            r#"{"agent_id":"a","show_id":1,"display_mode":"native","locally_closed":false}"#
        ).unwrap();
        assert_eq!(legacy.muted, None);
        let migrated: SavedParticipant = serde_json::from_str(
            r#"{"agent_id":"a","show_id":1,"display_mode":"raster","locally_closed":false}"#,
        ).unwrap();
        assert_eq!(migrated.display_mode, DisplayMode::Pse);
        let encoded = serde_json::to_string(&migrated).unwrap();
        assert!(encoded.contains("\"display_mode\":\"pse\""));
        let again: SavedParticipant = serde_json::from_str(&encoded).unwrap();
        assert_eq!(again.display_mode, DisplayMode::Pse);
    }

    #[test]
    fn durable_write_keeps_previous_file_until_rename() {
        let dir = dir("atomic");
        let path = state_path_for(&dir);
        let first = serde_json::to_vec(&state()).unwrap();
        write_durable(&path, 1, &first, &Arc::new(Mutex::new(WriteGate::default()))).unwrap();
        assert!(matches!(load(&path), LoadOutcome::Loaded(_)));
        let mut newer = state();
        newer.position = Some(4);
        let second = serde_json::to_vec(&newer).unwrap();
        let gate = Arc::new(Mutex::new(WriteGate::default()));
        write_durable(&path, 2, &second, &gate).unwrap();
        match load(&path) {
            LoadOutcome::Loaded(saved) => assert_eq!(saved.position, Some(4)),
            other => panic!("ожидалось новое состояние: {other:?}")
        }
        assert!(!std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .any(|entry| entry.path().extension().is_some_and(|ext| ext == "tmp")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn two_stores_cannot_write_one_profile_state() {
        let dir = dir("lock");
        let path = state_path_for(&dir);
        let mut first = ActiveShowStore::open(path.clone(), locks());
        first.request_critical(&state()).unwrap();
        let path2 = path.clone();
        let second_disabled = std::thread::spawn(move || {
            let mut second = ActiveShowStore::open(path2, locks());
            second.request_critical(&state()).is_err() && second.write_disabled()
        })
        .join()
        .unwrap();
        assert!(second_disabled, "второй Controller не должен писать состояние");
        let _ = first.flush(None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
