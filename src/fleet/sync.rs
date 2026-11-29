//! Этап 3: автоматическая синхронизация материалов Controller → Agent.
//!
//! Менеджер живёт в отдельном потоке, хеширует файлы, держит ограниченную
//! очередь передач (не более четырёх одновременно) и публикует компактный
//! снимок состояния для интерфейса. Содержимое читается блоками, в память
//! целиком не загружается.

use super::protocol::{ControllerToAgent, FileMeta, FileOfferResult};
use super::transfer::{encode_chunk, sha256_file_cancellable, CHUNK_BYTES, MAX_FILE_BYTES};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};

/// Максимум одновременно активных файловых передач Controller.
pub const MAX_ACTIVE_TRANSFERS: usize = 4;
/// Тайм-аут ожидания ответа Agent на этапе передачи.
const TRANSFER_TIMEOUT: Duration = Duration::from_secs(120);
/// Ожидание решения по FileOffer: проверка SHA-256 большого кэша на Agent
/// может быть длительной, но остаётся ограниченной.
const OFFER_DECISION_TIMEOUT: Duration = Duration::from_secs(180);
/// Ожидание фактического освобождения ресурсов Agent после отмены.
const CANCEL_ACK_TIMEOUT: Duration = Duration::from_secs(180);
/// Сколько хранить сведения об отменённых transfer_id в сессии.
pub(crate) const CANCELLED_TTL: Duration = Duration::from_secs(120);
pub(crate) const CANCELLED_MAX: usize = 128;
/// Как часто менеджер просыпается для проверки тайм-аутов.
const TICK: Duration = Duration::from_millis(100);

/// Материал, который нужно иметь на Agent. Ключ стабилен внутри Controller
/// (`i:<id>` для презентации, `a:<id>` для аудио).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaterialSource {
    pub key: String,
    pub name: String,
    pub path: PathBuf,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileStatus {
    pub ready: usize,
    pub total: usize,
    pub active: bool,
    /// Идёт вычисление SHA-256 исходника.
    pub hashing: bool,
    pub failed: usize,
    /// 0..100 для активной передачи.
    pub percent: u8,
    pub local_error: bool,
    /// Последняя причина ошибки — для журнала и подсказки.
    pub last_error: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MaterialAgentStatus {
    pub ready: bool,
    pub error: Option<String>,
}

/// Авторитетная связь элемента списка с объектом кэша и готовностью по AgentId.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MaterialStatus {
    pub file: Option<FileMeta>,
    pub agents: HashMap<String, MaterialAgentStatus>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub files: HashMap<String, FileStatus>,
    pub materials: HashMap<String, MaterialStatus>,
    pub errors: usize,
    pub error_agents: usize,
    pub capable_agents: usize,
    pub unsupported_agents: usize,
}

/// Запрос на отмену конкретной передачи. Идёт отдельным неограниченным
/// каналом: управляющий канал может быть заполнен, но отмена не должна теряться.
#[derive(Clone, Debug)]
pub struct CancelRequest {
    pub transfer_id: u64,
    pub reason: String,
}

/// Канал сессии, через который менеджер отправляет файл конкретному Agent.
#[derive(Clone)]
pub struct SessionIo {
    pub ctrl: tokio::sync::mpsc::Sender<ControllerToAgent>,
    pub data: tokio::sync::mpsc::Sender<SessionData>,
    pub cancel: tokio::sync::mpsc::UnboundedSender<CancelRequest>,
    /// Аварийный сброс сессии, если Agent не подтвердил освобождение после отмены.
    pub reset: tokio::sync::mpsc::UnboundedSender<()>,
    pub session_id: u64,
}

struct CancelPending {
    transfer_id: u64,
    deadline: Instant,
    reset_sent: bool,
}

/// Данные сессии. Блоки и завершающий FileFinish идут одним FIFO-каналом:
/// управляющее сообщение не может обогнать ещё не отправленные байты.
pub enum SessionData {
    Chunk(Vec<u8>),
    Control(ControllerToAgent),
}

/// Ответы Agent, которые session_loop пересылает менеджеру.
#[derive(Clone, Debug)]
pub enum TransferResponse {
    OfferResult { transfer_id: u64, result: FileOfferResult },
    Ready { transfer_id: u64, sha256: String },
    Failed { transfer_id: u64, reason: String },
}

pub enum Input {
    SetMaterials(Vec<MaterialSource>),
    AgentOnline {
        agent_id: String,
        session_id: u64,
        file_transfer: bool,
        io: SessionIo,
    },
    AgentOffline { agent_id: String, session_id: u64 },
    Response { agent_id: String, session_id: u64, response: TransferResponse },
    /// Локальная ошибка отправки (файл/сессия/канал).
    LocalFail { agent_id: String, session_id: u64, transfer_id: u64, reason: String },
    /// Источник изменился между хешированием и отправкой.
    SourceChanged { agent_id: String, session_id: u64, transfer_id: u64, key: String },
    /// Все блоки и FileFinish отправлены, ждём FileReady.
    WorkerFinished { agent_id: String, session_id: u64, transfer_id: u64 },
    Progress { agent_id: String, transfer_id: u64, sent: u64 },
    Retry,
    Stop,
}

struct Material {
    key: String,
    name: String,
    path: PathBuf,
    sha: Option<String>,
    size: u64,
    mtime_ms: u64,
    hashing: bool,
    local_error: Option<String>,
}

#[derive(Clone, Debug)]
enum FileState {
    Unknown,
    Ready,
    Failed(String),
}

struct AgentConn {
    session_id: u64,
    capable: bool,
    io: SessionIo,
    files: HashMap<String, FileState>,
    active: Option<Active>,
    /// Отмена отправлена, ждём подтверждения освобождения ресурсов Agent.
    cancelling: Option<CancelPending>,
}

enum Phase {
    Offering,
    Uploading,
    AwaitingReady,
}

struct Active {
    transfer_id: u64,
    key: String,
    sha: String,
    cancel: Arc<AtomicBool>,
    decision: Sender<Decision>,
    deadline: Instant,
    phase: Phase,
    percent: u8,
    thread: Option<std::thread::JoinHandle<()>>,
}

enum Decision {
    Upload,
    Cancel,
}

struct HashJob {
    key: String,
    path: PathBuf,
    attempts: u8,
}

/// Публичный дескриптор менеджера для GUI и ShutdownBarrier.
pub struct Handle {
    tx: Sender<Input>,
    snapshot: Arc<Mutex<Snapshot>>,
    join: Option<std::thread::JoinHandle<()>>,
    done: Arc<AtomicBool>,
}

impl Handle {
    pub fn start(wake: Arc<dyn Fn() + Send + Sync>) -> Handle {
        let (tx, rx) = channel();
        let snapshot = Arc::new(Mutex::new(Snapshot::default()));
        let done = Arc::new(AtomicBool::new(false));
        let manager = Manager {
            rx,
            tx: tx.clone(),
            snapshot: snapshot.clone(),
            wake,
            materials: Vec::new(),
            agents: HashMap::new(),
            next_transfer: 1,
            hash_tx: None,
            hash_join: None,
            stop: Arc::new(AtomicBool::new(false)),
        };
        let join = std::thread::Builder::new()
            .name("fleet-sync".into())
            .spawn(move || manager.run())
            .ok();
        Handle { tx, snapshot, join, done }
    }

    /// Канал для сервера Controller и публикации списка материалов.
    pub fn sender(&self) -> Sender<Input> {
        self.tx.clone()
    }

    /// Флаг фактического завершения менеджера для ShutdownBarrier.
    pub fn done_flag(&self) -> Arc<AtomicBool> {
        self.done.clone()
    }

    pub fn set_materials(&self, materials: Vec<MaterialSource>) {
        let _ = self.tx.send(Input::SetMaterials(materials));
    }

    pub fn retry(&self) {
        let _ = self.tx.send(Input::Retry);
    }

    pub fn snapshot(&self) -> Snapshot {
        self.snapshot.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Остановить менеджер и подтвердить фактическое завершение его потоков.
    pub fn stop_async(mut self) -> Option<Receiver<()>> {
        let _ = self.tx.send(Input::Stop);
        let done = self.done.clone();
        let Some(join) = self.join.take() else {
            done.store(true, Ordering::SeqCst);
            return None;
        };
        let (tx, rx) = channel();
        let _ = std::thread::Builder::new().name("fleet-sync-stop".into()).spawn(move || {
            let _ = join.join();
            done.store(true, Ordering::SeqCst);
            let _ = tx.send(());
        });
        Some(rx)
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // Не оставляем менеджер жить из-за собственного sender-а: при
        // аварийном пути без stop_async отправляем штатную остановку.
        if self.join.is_some() {
            let _ = self.tx.send(Input::Stop);
        }
    }
}

fn halt_active(mut active: Active) {
    active.cancel.store(true, Ordering::SeqCst);
    let _ = active.decision.send(Decision::Cancel);
    if let Some(t) = active.thread.take() {
        let _ = t.join();
    }
}

fn request_cancel(agent: &mut AgentConn, transfer_id: u64, reason: &str) {
    agent.cancelling = Some(CancelPending {
        transfer_id,
        deadline: Instant::now() + CANCEL_ACK_TIMEOUT,
        reset_sent: false,
    });
    let _ = agent.io.cancel.send(CancelRequest {
        transfer_id,
        reason: reason.to_string(),
    });
}

struct Manager {
    rx: Receiver<Input>,
    tx: Sender<Input>,
    snapshot: Arc<Mutex<Snapshot>>,
    wake: Arc<dyn Fn() + Send + Sync>,
    materials: Vec<Material>,
    agents: HashMap<String, AgentConn>,
    next_transfer: u64,
    hash_tx: Option<Sender<HashJob>>,
    hash_join: Option<std::thread::JoinHandle<()>>,
    stop: Arc<AtomicBool>,
}

impl Manager {
    fn run(mut self) {
        let (hash_tx, hash_rx) = channel::<HashJob>();
        let (hash_out, hash_events) = channel::<HashDone>();
        let stop = self.stop.clone();
        self.hash_join = std::thread::Builder::new()
            .name("fleet-hash".into())
            .spawn(move || hash_worker(hash_rx, hash_out, stop))
            .ok();
        self.hash_tx = Some(hash_tx);
        loop {
            if self.stop.load(Ordering::SeqCst) {
                break;
            }
            match self.rx.recv_timeout(TICK) {
                Ok(Input::Stop) => break,
                Ok(Input::SetMaterials(items)) => self.set_materials(items),
                Ok(Input::AgentOnline { agent_id, session_id, file_transfer, io }) => {
                    self.agent_online(agent_id, session_id, file_transfer, io);
                }
                Ok(Input::AgentOffline { agent_id, session_id }) => self.agent_offline(&agent_id, session_id),
                Ok(Input::Response { agent_id, session_id, response }) => {
                    self.response(&agent_id, session_id, response);
                }
                Ok(Input::LocalFail { agent_id, session_id, transfer_id, reason }) => {
                    self.local_fail(&agent_id, session_id, transfer_id, &reason);
                }
                Ok(Input::SourceChanged { agent_id, session_id, transfer_id, key }) => {
                    self.source_changed(&agent_id, session_id, transfer_id, &key);
                }
                Ok(Input::WorkerFinished { agent_id, session_id, transfer_id }) => {
                    self.worker_finished(&agent_id, session_id, transfer_id);
                }
                Ok(Input::Progress { agent_id, transfer_id, sent }) => {
                    self.progress(&agent_id, transfer_id, sent);
                }
                Ok(Input::Retry) => self.retry(),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            }
            while let Ok(done) = hash_events.try_recv() {
                self.hash_done(done);
            }
            self.expire();
            self.expire_cancels();
            self.schedule();
            self.publish(false);
        }
        self.stop.store(true, Ordering::SeqCst);
        for agent in self.agents.values_mut() {
            if let Some(active) = agent.active.take() {
                request_cancel(agent, active.transfer_id, "синхронизация остановлена");
                halt_active(active);
            }
        }
        drop(self.hash_tx.take());
        if let Some(t) = self.hash_join.take() {
            let _ = t.join();
        }
        self.publish(true);
        crate::jlog!("[FileSync] STOP");
    }

    fn set_materials(&mut self, sources: Vec<MaterialSource>) {
        let prior_shas: Vec<String> = self
            .materials
            .iter()
            .filter_map(|m| m.sha.clone())
            .collect();
        let mut old: HashMap<String, Material> = std::mem::take(&mut self.materials)
            .into_iter()
            .map(|m| (m.key.clone(), m))
            .collect();
        let mut next = Vec::with_capacity(sources.len());
        for src in sources {
            let prior = old.remove(&src.key);
            let mut m = match prior {
                Some(mut m) if m.path == src.path => {
                    m.name = src.name;
                    m
                }
                Some(_) | None => Material {
                    key: src.key,
                    name: src.name,
                    path: src.path,
                    sha: None,
                    size: 0,
                    mtime_ms: 0,
                    hashing: false,
                    local_error: None,
                },
            };
            // Источник мог измениться, пока материал лежал в списке.
            let (size, mtime) = meta(&m.path);
            if m.sha.is_some() && (size != m.size || mtime != m.mtime_ms) {
                m.sha = None;
                m.local_error = None;
            }
            next.push(m);
        }
        self.materials = next;
        // Удалённые ключи и заменённые источники: отменяем только те sha,
        // на которые больше никто не ссылается.
        let used: HashSet<String> = self.materials.iter().filter_map(|m| m.sha.clone()).collect();
        let removed: Vec<String> = prior_shas.into_iter().filter(|s| !used.contains(s)).collect();
        for sha in removed {
            self.cancel_sha(&sha, "материал удалён из списка");
            for a in self.agents.values_mut() {
                a.files.remove(&sha);
            }
        }
        self.hash_pending_materials();
        self.publish(true);
    }

    fn hash_pending_materials(&mut self) {
        for m in self.materials.iter_mut() {
            if m.sha.is_some() || m.hashing || m.local_error.is_some() {
                continue;
            }
            let Some(tx) = &self.hash_tx else { continue };
            let (size, mtime) = meta(&m.path);
            if size > MAX_FILE_BYTES {
                m.local_error = Some(format!(
                    "файл больше допустимых {} ГиБ",
                    MAX_FILE_BYTES / (1024 * 1024 * 1024)
                ));
                continue;
            }
            if tx.send(HashJob { key: m.key.clone(), path: m.path.clone(), attempts: 0 }).is_ok() {
                m.hashing = true;
                m.size = size;
                m.mtime_ms = mtime;
            }
        }
        self.publish(false);
    }

    fn hash_done(&mut self, done: HashDone) {
        let Some(idx) = self
            .materials
            .iter()
            .position(|m| m.key == done.key && m.path == done.path)
        else {
            return;
        };
        let mut old_sha = None;
        let mut new_sha = None;
        {
            let m = &mut self.materials[idx];
            m.hashing = false;
            match done.result {
                Ok((sha, size, mtime)) if done.mtime_before == mtime => {
                    if m.sha.as_deref() != Some(sha.as_str()) {
                        old_sha = m.sha.replace(sha.clone());
                    }
                    m.size = size;
                    m.mtime_ms = mtime;
                    m.local_error = None;
                    new_sha = Some(sha.clone());
                    crate::jlog!("[FileSync] HASH key={} size={} sha={}", m.key, size, &sha[..sha.len().min(12)]);
                }
                Ok(_) => {
                    // Файл менялся во время хеширования — повторим один раз.
                    if done.attempts < 1 {
                        if let Some(tx) = &self.hash_tx {
                            let _ = tx.send(HashJob { key: m.key.clone(), path: m.path.clone(), attempts: done.attempts + 1 });
                            m.hashing = true;
                        }
                    } else {
                        m.local_error = Some("файл меняется во время подготовки".into());
                    }
                }
                Err(e) => {
                    crate::jlog!("[FileSync] HASH_FAIL key={} reason={e}", m.key);
                    m.local_error = Some(e);
                    m.sha = None;
                }
            }
        }
        if let Some(old) = old_sha {
            let used = self.materials.iter().any(|m| m.sha.as_deref() == Some(old.as_str()));
            if !used {
                self.cancel_sha(&old, "содержимое файла изменилось");
                for a in self.agents.values_mut() {
                    a.files.remove(&old);
                }
            }
        }
        if let Some(sha) = new_sha {
            for a in self.agents.values_mut() {
                a.files.remove(&sha);
            }
        }
        self.publish(true);
    }

    fn agent_online(&mut self, agent_id: String, session_id: u64, file_transfer: bool, io: SessionIo) {
        // Перед сверкой кэша нового Agent проверяем актуальность источников:
        // старый Cached не должен относиться к уже изменённому файлу.
        self.refresh_materials();
        // Повторная регистрация того же AgentId не должна оставлять worker
        // прошлой сессии: новый сеанс всегда сверяет кэш заново.
        if let Some(old) = self.agents.remove(&agent_id) {
            if let Some(active) = old.active {
                halt_active(active);
            }
        }
        self.agents.insert(agent_id, AgentConn {
            session_id,
            capable: file_transfer,
            io,
            files: HashMap::new(),
            active: None,
            cancelling: None,
        });
        self.publish(true);
    }

    fn agent_offline(&mut self, agent_id: &str, session_id: u64) {
        let Some(agent) = self.agents.get_mut(agent_id) else { return };
        if agent.session_id != session_id {
            return;
        }
        if let Some(mut active) = agent.active.take() {
            active.cancel.store(true, Ordering::SeqCst);
            let _ = active.decision.send(Decision::Cancel);
            if let Some(t) = active.thread.take() {
                let _ = t.join();
            }
        }
        self.agents.remove(agent_id);
        self.publish(true);
    }

    fn response(&mut self, agent_id: &str, session_id: u64, response: TransferResponse) {
        let Some(agent) = self.agents.get_mut(agent_id) else { return };
        if agent.session_id != session_id {
            return;
        }
        // Подтверждение освобождения после отмены: Agent присылает FileFailed
        // (в том числе для отменённого pending_finish), реже — запоздавший
        // FileReady. Ресурсы освобождены, следующую передачу можно планировать.
        let cancel_ack = match &response {
            TransferResponse::Failed { transfer_id, .. } | TransferResponse::Ready { transfer_id, .. } => {
                agent.cancelling.as_ref().is_some_and(|c| c.transfer_id == *transfer_id)
            }
            _ => false,
        };
        if cancel_ack {
            let id = agent.cancelling.as_ref().map(|c| c.transfer_id).unwrap_or(0);
            agent.cancelling = None;
            crate::jlog!("[FileSync] CANCEL_ACK agent={agent_id} transfer={id}");
            self.publish(true);
            return;
        }
        let Some(mut active) = agent.active.take() else { return };
        let tid = active.transfer_id;
        let sha = active.sha.clone();
        let key = active.key.clone();
        let mut stale: Option<(String, String)> = None;
        match response {
            TransferResponse::OfferResult { transfer_id, result } if transfer_id == tid => match result {
                FileOfferResult::Cached => {
                    halt_active(active);
                    // Cached действителен только для актуального содержимого.
                    if material_source_current(&self.materials, &key, &sha) {
                        agent.files.insert(sha.clone(), FileState::Ready);
                        crate::jlog!("[FileSync] CACHED agent={agent_id} sha={}", &sha[..sha.len().min(12)]);
                    } else {
                        stale = Some((key.clone(), sha.clone()));
                    }
                }
                FileOfferResult::NeedUpload => {
                    active.phase = Phase::Uploading;
                    active.deadline = Instant::now() + TRANSFER_TIMEOUT;
                    let _ = active.decision.send(Decision::Upload);
                    agent.active = Some(active);
                    self.publish(true);
                    return;
                }
                FileOfferResult::Rejected(reason) => {
                    halt_active(active);
                    agent.files.insert(sha.clone(), FileState::Failed(reason));
                }
            },
            TransferResponse::Ready { transfer_id, sha256 } if transfer_id == tid => {
                halt_active(active);
                if !material_source_current(&self.materials, &key, &sha) {
                    stale = Some((key.clone(), sha.clone()));
                } else if sha256.eq_ignore_ascii_case(&sha) {
                    agent.files.insert(sha.clone(), FileState::Ready);
                    crate::jlog!("[FileSync] READY agent={agent_id} sha={}", &sha[..sha.len().min(12)]);
                } else {
                    agent.files.insert(sha.clone(), FileState::Failed("неверный SHA-256 в подтверждении".into()));
                }
            }
            TransferResponse::Failed { transfer_id, reason } if transfer_id == tid => {
                halt_active(active);
                agent.files.insert(sha.clone(), FileState::Failed(reason.clone()));
                crate::jlog!("[FileSync] FAILED agent={agent_id} sha={} reason={reason}", &sha[..sha.len().min(12)]);
            }
            _ => {
                agent.active = Some(active);
                return;
            }
        }
        if let Some((key, old_sha)) = stale {
            self.invalidate_stale_source(&key, &old_sha);
            return;
        }
        self.publish(true);
    }

    /// Источник изменился уже после проверки в worker. Снимаем старый SHA-256
    /// и запускаем повторное хеширование; другие Agent получат новый объект.
    fn invalidate_stale_source(&mut self, key: &str, old_sha: &str) {
        if let Some(m) = self.materials.iter_mut().find(|m| m.key == key) {
            if m.sha.as_deref() == Some(old_sha) {
                m.sha = None;
                m.hashing = false;
                m.local_error = None;
            }
        }
        let used = self.materials.iter().any(|m| m.sha.as_deref() == Some(old_sha));
        if !used {
            self.cancel_sha(old_sha, "исходный файл изменился");
            for a in self.agents.values_mut() {
                a.files.remove(old_sha);
            }
        }
        crate::jlog!("[FileSync] SOURCE_CHANGED key={key}");
        self.hash_pending_materials();
        self.publish(true);
    }

    fn local_fail(&mut self, agent_id: &str, session_id: u64, transfer_id: u64, reason: &str) {
        let Some(agent) = self.agents.get_mut(agent_id) else { return };
        if agent.session_id != session_id || agent.active.as_ref().is_none_or(|a| a.transfer_id != transfer_id) {
            return;
        }
        let Some(active) = agent.active.take() else { return };
        let sha = active.sha.clone();
        request_cancel(agent, transfer_id, "ошибка Controller при передаче");
        halt_active(active);
        agent.files.insert(sha, FileState::Failed(reason.into()));
        crate::jlog!("[FileSync] LOCAL_FAIL agent={agent_id} reason={reason}");
        self.publish(true);
    }

    fn source_changed(&mut self, agent_id: &str, session_id: u64, transfer_id: u64, key: &str) {
        let old_sha = {
            let Some(agent) = self.agents.get_mut(agent_id) else { return };
            if agent.session_id != session_id || agent.active.as_ref().is_none_or(|a| a.transfer_id != transfer_id) {
                return;
            }
            let Some(active) = agent.active.take() else { return };
            let old_sha = active.sha.clone();
            request_cancel(agent, transfer_id, "исходный файл изменился");
            halt_active(active);
            old_sha
        };
        if let Some(m) = self.materials.iter_mut().find(|m| m.key == key) {
            m.sha = None;
            m.hashing = false;
            m.local_error = None;
        }
        let still_used = self.materials.iter().any(|m| m.sha.as_deref() == Some(old_sha.as_str()));
        if !still_used {
            self.cancel_sha(&old_sha, "содержимое файла изменилось");
            for a in self.agents.values_mut() {
                a.files.remove(&old_sha);
            }
        }
        crate::jlog!("[FileSync] SOURCE_CHANGED key={key}");
        self.hash_pending_materials();
        self.publish(true);
    }

    fn worker_finished(&mut self, agent_id: &str, session_id: u64, transfer_id: u64) {
        let Some(agent) = self.agents.get_mut(agent_id) else { return };
        if agent.session_id != session_id {
            return;
        }
        if let Some(active) = agent.active.as_mut() {
            if active.transfer_id == transfer_id {
                active.phase = Phase::AwaitingReady;
                active.deadline = Instant::now() + TRANSFER_TIMEOUT;
            }
        }
    }

    fn progress(&mut self, agent_id: &str, transfer_id: u64, sent: u64) {
        let Some(agent) = self.agents.get_mut(agent_id) else { return };
        let Some(active) = agent.active.as_mut() else { return };
        if active.transfer_id != transfer_id {
            return;
        }
        let total = self
            .materials
            .iter()
            .find(|m| m.sha.as_deref() == Some(active.sha.as_str()))
            .map(|m| m.size)
            .unwrap_or(0);
        if total > 0 {
            active.percent = sent
                .min(total)
                .saturating_mul(100)
                .checked_div(total)
                .unwrap_or(100)
                .min(100) as u8;
        }
        // Идёт реальный прогресс — продлеваем сессию, не увеличивая общий
        // inactivity timeout соединения.
        active.deadline = Instant::now() + TRANSFER_TIMEOUT;
        self.publish(false);
    }

    /// Актуализировать размер/mtime всех источников. Вызывается перед
    /// подключением нового Agent и перед повторной отправкой; постоянного
    /// watcher нет. Изменённый источник теряет старый SHA-256 и хешируется
    /// заново, а его прежние передачи/готовность снимаются.
    fn refresh_materials(&mut self) {
        let mut old_shas = Vec::new();
        for m in &mut self.materials {
            let (size, mtime) = meta(&m.path);
            if m.sha.is_some() && (size != m.size || mtime != m.mtime_ms) {
                if let Some(old) = m.sha.take() {
                    old_shas.push(old);
                }
                m.local_error = None;
            }
        }
        for old in old_shas {
            let used = self.materials.iter().any(|m| m.sha.as_deref() == Some(old.as_str()));
            if !used {
                self.cancel_sha(&old, "исходный файл изменился");
                for a in self.agents.values_mut() {
                    a.files.remove(&old);
                }
            }
        }
        self.hash_pending_materials();
        self.publish(true);
    }

    fn retry(&mut self) {
        // Сначала проверяем источник: старый SHA-256 не должен считаться
        // актуальным для изменившегося файла.
        self.refresh_materials();
        for agent in self.agents.values_mut() {
            if !agent.capable {
                continue;
            }
            // Ошибочные задания занятого Agent тоже переводим в ожидание:
            // текущую корректную передачу не отменяем, дубликат не создаём.
            let keys: Vec<String> = agent
                .files
                .iter()
                .filter(|(_, s)| matches!(s, FileState::Failed(_)))
                .map(|(k, _)| k.clone())
                .collect();
            for sha in keys {
                agent.files.insert(sha, FileState::Unknown);
            }
        }
        for m in self.materials.iter_mut() {
            if m.local_error.take().is_some() {
                m.sha = None;
                m.hashing = false;
            }
        }
        self.hash_pending_materials();
        self.publish(true);
    }

    fn expire_cancels(&mut self) {
        let now = Instant::now();
        for (agent_id, agent) in self.agents.iter_mut() {
            let Some(cancel) = agent.cancelling.as_mut() else { continue };
            if cancel.reset_sent || now < cancel.deadline {
                continue;
            }
            cancel.reset_sent = true;
            crate::jlog!(
                "[FileSync] CANCEL_ACK_TIMEOUT agent={agent_id} transfer={} — сброс сессии",
                cancel.transfer_id
            );
            let _ = agent.io.reset.send(());
        }
    }

    fn expire(&mut self) {        let now = Instant::now();
        for agent in self.agents.values_mut() {
            let expired = agent.active.as_ref().is_some_and(|a| now >= a.deadline);
            if !expired {
                continue;
            }
            let Some(active) = agent.active.take() else { continue };
            let sha = active.sha.clone();
            request_cancel(agent, active.transfer_id, "тайм-аут передачи");
            halt_active(active);
            agent.files.insert(sha, FileState::Failed("тайм-аут передачи".into()));
        }
    }

    fn cancel_sha(&mut self, sha: &str, reason: &str) {
        for agent in self.agents.values_mut() {
            let Some(active) = agent.active.take() else { continue };
            if active.sha != sha {
                agent.active = Some(active);
                continue;
            }
            request_cancel(agent, active.transfer_id, reason);
            halt_active(active);
        }
    }

    fn schedule(&mut self) {
        let mut active_count = self.agents.values().filter(|a| a.active.is_some()).count();
        if active_count >= MAX_ACTIVE_TRANSFERS {
            return;
        }
        let materials: Vec<(String, String, String, PathBuf, u64, u64)> = self
            .materials
            .iter()
            .filter_map(|m| m.sha.clone().map(|sha| (sha, m.key.clone(), m.name.clone(), m.path.clone(), m.size, m.mtime_ms)))
            .collect();
        for (agent_id, agent) in self.agents.iter_mut() {
            if active_count >= MAX_ACTIVE_TRANSFERS {
                break;
            }
            if !agent.capable || agent.active.is_some() || agent.cancelling.is_some() {
                continue;
            }
            let next = materials.iter().find(|(sha, ..)| {
                matches!(agent.files.get(sha), None | Some(FileState::Unknown))
            });
            let Some((sha, key, name, path, size, mtime)) = next else { continue };
            let transfer_id = self.next_transfer;
            self.next_transfer = self.next_transfer.saturating_add(1);
            let (decision_tx, decision_rx) = channel::<Decision>();
            let cancel = Arc::new(AtomicBool::new(false));
            let tx = self.tx.clone();
            let io = agent.io.clone();
            let meta = FileMeta { sha256: sha.clone(), size: *size, name: name.clone() };
            let (path, cancel2) = (path.clone(), cancel.clone());
            let (mtime2, size2) = (*mtime, *size);
            let (agent2, key2) = (agent_id.clone(), key.clone());
            let thread = std::thread::Builder::new()
                .name("file-send".into())
                .spawn(move || transfer_worker(transfer_id, agent2, key2, io, meta, path, size2, mtime2, decision_rx, cancel2, tx))
                .ok();
            agent.files.insert(sha.clone(), FileState::Unknown);
            agent.active = Some(Active {
                transfer_id,
                key: key.clone(),
                sha: sha.clone(),
                cancel,
                decision: decision_tx,
                deadline: Instant::now() + TRANSFER_TIMEOUT,
                phase: Phase::Offering,
                percent: 0,
                thread,
            });
            active_count += 1;
            crate::jlog!("[FileSync] START agent={agent_id} transfer={transfer_id} sha={}", &sha[..sha.len().min(12)]);
        }
    }

    fn publish(&mut self, force: bool) {
        let capable: Vec<(&String, &AgentConn)> = self.agents.iter().filter(|(_, a)| a.capable).collect();
        let total = capable.len();
        let unsupported = self.agents.values().filter(|a| !a.capable).count();
        let mut files = HashMap::new();
        let mut materials = HashMap::new();
        let mut errors = 0usize;
        let mut error_agents = HashSet::new();
        for m in &self.materials {
            let mut st = FileStatus {
                total,
                local_error: m.local_error.is_some(),
                last_error: m.local_error.clone(),
                hashing: m.hashing,
                ..Default::default()
            };
            let mut material = MaterialStatus::default();
            if m.local_error.is_some() {
                errors += 1;
            }
            if let Some(sha) = &m.sha {
                material.file = Some(FileMeta { sha256: sha.clone(), size: m.size, name: m.name.clone() });
                for (agent_id, a) in &capable {
                    let mut agent_status = MaterialAgentStatus::default();
                    match a.files.get(sha) {
                        Some(FileState::Ready) => {
                            st.ready += 1;
                            agent_status.ready = true;
                        }
                        Some(FileState::Failed(reason)) => {
                            st.failed += 1;
                            agent_status.error = Some(reason.clone());
                            if st.last_error.is_none() {
                                st.last_error = Some(reason.clone());
                            }
                            errors += 1;
                            error_agents.insert((*agent_id).clone());
                        }
                        _ => {}
                    }
                    if let Some(active) = &a.active {
                        if &active.sha == sha {
                            st.active = true;
                            st.percent = active.percent;
                        }
                    }
                    material.agents.insert((*agent_id).clone(), agent_status);
                }
            }
            files.insert(m.key.clone(), st.clone());
            materials.insert(m.key.clone(), material);
        }
        let next = Snapshot {
            files,
            materials,
            errors,
            error_agents: error_agents.len(),
            capable_agents: total,
            unsupported_agents: unsupported,
        };
        let changed = {
            let mut guard = self.snapshot.lock().unwrap_or_else(|e| e.into_inner());
            if *guard == next {
                false
            } else {
                *guard = next;
                true
            }
        };
        if changed || force {
            (self.wake)();
        }
    }
}

struct HashDone {
    key: String,
    path: PathBuf,
    attempts: u8,
    mtime_before: u64,
    result: Result<(String, u64, u64), String>,
}

fn hash_worker(rx: Receiver<HashJob>, out: Sender<HashDone>, stop: Arc<AtomicBool>) {
    while let Ok(job) = rx.recv() {
        if stop.load(Ordering::SeqCst) {
            break;
        }
        let (_, mtime_before) = meta(&job.path);
        let result = sha256_file_cancellable(&job.path, &stop).map(|sha| {
            let (size, mtime) = meta(&job.path);
            (sha, size, mtime)
        });
        let _ = out.send(HashDone {
            key: job.key,
            path: job.path,
            attempts: job.attempts,
            mtime_before,
            result,
        });
        if stop.load(Ordering::SeqCst) {
            break;
        }
    }
}

fn meta(path: &PathBuf) -> (u64, u64) {
    let Ok(m) = std::fs::metadata(path) else { return (0, 0) };
    let mtime = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0);
    (m.len(), mtime)
}

fn material_source_current(materials: &[Material], key: &str, sha: &str) -> bool {
    let Some(m) = materials.iter().find(|m| m.key == key) else { return false };
    if m.sha.as_deref() != Some(sha) {
        return false;
    }
    let (size, mtime) = meta(&m.path);
    size == m.size && mtime == m.mtime_ms
}

/// Отправить сообщение в ограниченный канал сессии, не блокируясь навсегда:
/// при заполнении проверяем отмену и ждём освобождения слота.
fn send_session<T>(
    tx: &tokio::sync::mpsc::Sender<T>,
    mut msg: T,
    cancel: &AtomicBool,
) -> Result<(), ()> {
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Err(());
        }
        match tx.try_send(msg) {
            Ok(()) => return Ok(()),
            Err(tokio::sync::mpsc::error::TrySendError::Full(back)) => {
                msg = back;
                std::thread::sleep(Duration::from_millis(2));
            }
            Err(tokio::sync::mpsc::error::TrySendError::Closed(_)) => return Err(()),
        }
    }
}

/// Отправить один файл. Блокирующий поток: читает по 32 КиБ и ждёт решения
/// менеджера после FileOffer. Ограничение параллелизма — в менеджере.
#[allow(clippy::too_many_arguments)]
fn transfer_worker(
    transfer_id: u64,
    agent_id: String,
    key: String,
    io: SessionIo,
    file_meta: FileMeta,
    path: PathBuf,
    size: u64,
    mtime_ms: u64,
    decision: Receiver<Decision>,
    cancel: Arc<AtomicBool>,
    sync: Sender<Input>,
) {
    let offer = ControllerToAgent::FileOffer { transfer_id, file: file_meta };
    if send_session(&io.ctrl, offer, &cancel).is_err() {
        if !cancel.load(Ordering::SeqCst) {
            send_worker_fail(&sync, &agent_id, io.session_id, transfer_id, "сессия закрыта".into());
        }
        return;
    }
    let decision = match decision.recv_timeout(OFFER_DECISION_TIMEOUT) {
        Ok(d) => d,
        Err(_) => {
            send_worker_fail(&sync, &agent_id, io.session_id, transfer_id, "Agent не ответил на предложение файла".into());
            return;
        }
    };
    match decision {
        Decision::Cancel => return,
        Decision::Upload => {}
    }
    if cancel.load(Ordering::SeqCst) {
        return;
    }
    // Проверяем, что источник не изменился между хешированием и отправкой.
    let (now_size, now_mtime) = meta_now(&path);
    if now_size != size || now_mtime != mtime_ms {
        let _ = sync.send(Input::SourceChanged {
            agent_id, session_id: io.session_id, transfer_id, key,
        });
        return;
    }
    let mut file = match std::fs::File::open(&path) {
        Ok(f) => f,
        Err(e) => {
            send_worker_fail(&sync, &agent_id, io.session_id, transfer_id, format!("источник не открывается: {e}"));
            return;
        }
    };
    let mut sent = 0u64;
    let mut last_percent = 0u64;
    let mut buf = vec![0u8; CHUNK_BYTES];
    loop {
        if cancel.load(Ordering::SeqCst) {
            return;
        }
        use std::io::Read;
        let n = match file.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) => {
                send_worker_fail(&sync, &agent_id, io.session_id, transfer_id, format!("ошибка чтения источника: {e}"));
                return;
            }
        };
        if sent + n as u64 > size {
            send_worker_fail(&sync, &agent_id, io.session_id, transfer_id, "источник вырос во время передачи".into());
            return;
        }
        let frame = encode_chunk(transfer_id, sent, &buf[..n]);
        if send_session(&io.data, SessionData::Chunk(frame), &cancel).is_err() {
            if !cancel.load(Ordering::SeqCst) {
                send_worker_fail(&sync, &agent_id, io.session_id, transfer_id, "сессия закрыта во время передачи".into());
            }
            return;
        }
        sent += n as u64;
        let percent = sent
            .saturating_mul(100)
            .checked_div(size)
            .unwrap_or(100)
            .min(100);
        if percent != last_percent {
            last_percent = percent;
            let _ = sync.send(Input::Progress { agent_id: agent_id.clone(), transfer_id, sent });
        }
    }
    let (now_size, now_mtime) = meta_now(&path);
    if now_size != size || now_mtime != mtime_ms {
        let _ = sync.send(Input::SourceChanged {
            agent_id, session_id: io.session_id, transfer_id, key,
        });
        return;
    }
    if send_session(
        &io.data,
        SessionData::Control(ControllerToAgent::FileFinish { transfer_id }),
        &cancel,
    )
    .is_err()
    {
        if !cancel.load(Ordering::SeqCst) {
            send_worker_fail(&sync, &agent_id, io.session_id, transfer_id, "сессия закрыта перед FileFinish".into());
        }
        return;
    }
    let _ = sync.send(Input::WorkerFinished {
        agent_id,
        session_id: io.session_id,
        transfer_id,
    });
}

fn meta_now(path: &PathBuf) -> (u64, u64) {
    meta(path)
}

fn send_worker_fail(
    sync: &Sender<Input>,
    agent_id: &str,
    session_id: u64,
    transfer_id: u64,
    reason: String,
) {
    let _ = sync.send(Input::LocalFail {
        agent_id: agent_id.to_string(),
        session_id,
        transfer_id,
        reason,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fleet::protocol::FileOfferResult;
    use crate::fleet::transfer::decode_chunk;
    use sha2::{Digest, Sha256};
    use std::time::Duration;

    fn scratch(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "presentator_sync_{tag}_{}",
            crate::net::unique_prefix()
        ));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    fn recv_tokio<T>(
        rx: &mut tokio::sync::mpsc::Receiver<T>,
        timeout: Duration,
    ) -> Option<T> {
        let deadline = Instant::now() + timeout;
        loop {
            match rx.try_recv() {
                Ok(v) => return Some(v),
                Err(tokio::sync::mpsc::error::TryRecvError::Disconnected) => return None,
                Err(tokio::sync::mpsc::error::TryRecvError::Empty) => {
                    if Instant::now() >= deadline {
                        return None;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
        }
    }

    fn recv_unbounded<T>(
        rx: &mut tokio::sync::mpsc::UnboundedReceiver<T>,
        timeout: Duration,
    ) -> Option<T> {
        let deadline = Instant::now() + timeout;
        loop {
            match rx.try_recv() {
                Ok(v) => return Some(v),
                Err(tokio::sync::mpsc::error::TryRecvError::Disconnected) => return None,
                Err(tokio::sync::mpsc::error::TryRecvError::Empty) => {
                    if Instant::now() >= deadline {
                        return None;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
        }
    }

    fn wait_ready(handle: &Handle, key: &str, ready: usize) -> Snapshot {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let snap = handle.snapshot();
            if snap.files.get(key).is_some_and(|s| s.ready == ready && !s.active) {
                return snap;
            }
            assert!(Instant::now() < deadline, "готовность не наступила: {snap:?}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn agent_online(
        handle: &Handle,
    ) -> (
        tokio::sync::mpsc::Receiver<ControllerToAgent>,
        tokio::sync::mpsc::Receiver<SessionData>,
        tokio::sync::mpsc::UnboundedReceiver<CancelRequest>,
    ) {
        let (ctrl_tx, ctrl_rx) = tokio::sync::mpsc::channel(8);
        let (data_tx, data_rx) = tokio::sync::mpsc::channel(8);
        let (cancel_tx, cancel_rx) = tokio::sync::mpsc::unbounded_channel();
        let (reset_tx, _reset_rx) = tokio::sync::mpsc::unbounded_channel();
        let _ = handle.sender().send(Input::AgentOnline {
            agent_id: "agent-test".into(),
            session_id: 7,
            file_transfer: true,
            io: SessionIo { ctrl: ctrl_tx, data: data_tx, cancel: cancel_tx, reset: reset_tx, session_id: 7 },
        });
        (ctrl_rx, data_rx, cancel_rx)
    }

    #[test]
    fn manager_skips_upload_when_agent_reports_cached() {
        let root = scratch("cached");
        let file = root.join("deck.pptx");
        std::fs::write(&file, b"already there").unwrap();
        let handle = Handle::start(Arc::new(|| {}));
        handle.set_materials(vec![MaterialSource {
            key: "i:1".into(),
            name: "deck.pptx".into(),
            path: file,
        }]);
        let (mut ctrl_rx, _data_rx, _cancel_rx) = agent_online(&handle);
        let offer = recv_tokio(&mut ctrl_rx, Duration::from_secs(5)).expect("FileOffer");
        let transfer_id = match offer {
            ControllerToAgent::FileOffer { transfer_id, .. } => transfer_id,
            other => panic!("ожидался FileOffer: {other:?}"),
        };
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::OfferResult {
                transfer_id,
                result: FileOfferResult::Cached,
            },
        });
        let snap = wait_ready(&handle, "i:1", 1);
        assert_eq!(snap.capable_agents, 1);
        assert_eq!(snap.errors, 0);
        let _ = handle.stop_async();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn manager_stop_cancels_blocked_transfer_without_consumer() {
        let root = scratch("stop_blocked");
        let file = root.join("video.mp4");
        let data: Vec<u8> = vec![7u8; CHUNK_BYTES * 20];
        std::fs::write(&file, &data).unwrap();
        let handle = Handle::start(Arc::new(|| {}));
        handle.set_materials(vec![MaterialSource {
            key: "i:1".into(),
            name: "video.mp4".into(),
            path: file,
        }]);
        let (mut ctrl_rx, _data_rx, _cancel_rx) = agent_online(&handle);
        let offer = recv_tokio(&mut ctrl_rx, Duration::from_secs(5)).expect("FileOffer");
        let transfer_id = match offer {
            ControllerToAgent::FileOffer { transfer_id, .. } => transfer_id,
            other => panic!("ожидался FileOffer: {other:?}"),
        };
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::OfferResult {
                transfer_id,
                result: FileOfferResult::NeedUpload,
            },
        });
        // data_rx намеренно не вычитывается: очередь заполняется, worker ждёт.
        std::thread::sleep(Duration::from_millis(150));
        let done = handle.stop_async().expect("stop receiver");
        assert!(
            done.recv_timeout(Duration::from_secs(5)).is_ok(),
            "остановка не должна зависеть от приёмника данных"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn manager_sends_ordered_chunks_then_finish_for_upload() {
        let root = scratch("upload");
        let file = root.join("video.mp4");
        let data: Vec<u8> = (0..(CHUNK_BYTES * 2 + 777)).map(|i| (i % 251) as u8).collect();
        std::fs::write(&file, &data).unwrap();
        let sha = crate::fleet::transfer::hex(&Sha256::digest(&data));
        let handle = Handle::start(Arc::new(|| {}));
        handle.set_materials(vec![MaterialSource {
            key: "i:2".into(),
            name: "video.mp4".into(),
            path: file,
        }]);
        let (mut ctrl_rx, mut data_rx, _cancel_rx) = agent_online(&handle);
        let offer = recv_tokio(&mut ctrl_rx, Duration::from_secs(5)).expect("FileOffer");
        let transfer_id = match offer {
            ControllerToAgent::FileOffer { transfer_id, file } => {
                assert_eq!(file.sha256, sha);
                assert_eq!(file.size, data.len() as u64);
                transfer_id
            }
            other => panic!("ожидался FileOffer: {other:?}"),
        };
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::OfferResult {
                transfer_id,
                result: FileOfferResult::NeedUpload,
            },
        });
        let mut assembled = Vec::new();
        let mut finished = false;
        while let Some(item) = recv_tokio(&mut data_rx, Duration::from_secs(5)) {
            match item {
                SessionData::Chunk(frame) => {
                    let (id, offset, chunk) = decode_chunk(&frame).unwrap();
                    assert_eq!(id, transfer_id);
                    assert_eq!(offset, assembled.len() as u64);
                    assembled.extend_from_slice(chunk);
                }
                SessionData::Control(ControllerToAgent::FileFinish { transfer_id: id }) => {
                    assert_eq!(id, transfer_id);
                    finished = true;
                    break;
                }
                SessionData::Control(other) => panic!("неожиданное управляющее сообщение: {other:?}"),
            }
        }
        assert!(finished, "FileFinish должен идти после всех блоков");
        assert_eq!(assembled, data);
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::Ready { transfer_id, sha256: sha },
        });
        wait_ready(&handle, "i:2", 1);
        let _ = handle.stop_async();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn only_capable_agents_count_in_denominator() {
        let root = scratch("unsupported");
        let file = root.join("deck.pptx");
        std::fs::write(&file, b"x").unwrap();
        let handle = Handle::start(Arc::new(|| {}));
        handle.set_materials(vec![MaterialSource {
            key: "i:1".into(),
            name: "deck.pptx".into(),
            path: file,
        }]);
        let (ctrl_tx, _ctrl_rx) = tokio::sync::mpsc::channel(8);
        let (data_tx, _data_rx) = tokio::sync::mpsc::channel(8);
        let _ = handle.sender().send(Input::AgentOnline {
            agent_id: "old-agent".into(),
            session_id: 9,
            file_transfer: false,
            io: SessionIo { ctrl: ctrl_tx, data: data_tx, cancel: tokio::sync::mpsc::unbounded_channel().0, reset: tokio::sync::mpsc::unbounded_channel().0, session_id: 9 },
        });
        std::thread::sleep(Duration::from_millis(200));
        let snap = handle.snapshot();
        assert_eq!(snap.capable_agents, 0);
        assert_eq!(snap.unsupported_agents, 1);
        assert_eq!(snap.files.get("i:1").unwrap().total, 0);
        let _ = handle.stop_async();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn duplicate_content_links_share_one_transfer() {
        let root = scratch("duplicate");
        let file = root.join("deck.pptx");
        std::fs::write(&file, b"same bytes").unwrap();
        let handle = Handle::start(Arc::new(|| {}));
        handle.set_materials(vec![
            MaterialSource { key: "i:1".into(), name: "deck.pptx".into(), path: file.clone() },
            MaterialSource { key: "i:2".into(), name: "Копия.pptx".into(), path: file },
        ]);
        let (mut ctrl_rx, _data_rx, _cancel_rx) = agent_online(&handle);
        let offer = recv_tokio(&mut ctrl_rx, Duration::from_secs(5)).expect("FileOffer");
        let transfer_id = match offer {
            ControllerToAgent::FileOffer { transfer_id, .. } => transfer_id,
            other => panic!("ожидался FileOffer: {other:?}"),
        };
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::OfferResult {
                transfer_id,
                result: FileOfferResult::Cached,
            },
        });
        wait_ready(&handle, "i:1", 1);
        let snap = wait_ready(&handle, "i:2", 1);
        assert_eq!(snap.files.get("i:1").unwrap().ready, 1);
        // Второго предложения того же содержимого быть не должно.
        assert!(recv_tokio(&mut ctrl_rx, Duration::from_millis(300)).is_none());
        let _ = handle.stop_async();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn removing_material_stops_tracking_without_touching_other_files() {
        let root = scratch("remove");
        let a = root.join("a.pptx");
        let b = root.join("b.pdf");
        std::fs::write(&a, b"aaa").unwrap();
        std::fs::write(&b, b"bbb").unwrap();
        let handle = Handle::start(Arc::new(|| {}));
        handle.set_materials(vec![
            MaterialSource { key: "i:1".into(), name: "a.pptx".into(), path: a.clone() },
            MaterialSource { key: "i:2".into(), name: "b.pdf".into(), path: b.clone() },
        ]);
        std::thread::sleep(Duration::from_millis(200));
        handle.set_materials(vec![MaterialSource {
            key: "i:1".into(),
            name: "a.pptx".into(),
            path: a,
        }]);
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let snap = handle.snapshot();
            if !snap.files.contains_key("i:2") {
                assert_eq!(snap.files.len(), 1);
                break;
            }
            assert!(Instant::now() < deadline, "удалённый материал остался: {snap:?}");
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = handle.stop_async();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn retry_repeats_only_failed_material_and_clears_error() {
        let root = scratch("retry");
        let file = root.join("deck.pptx");
        std::fs::write(&file, b"retry payload").unwrap();
        let handle = Handle::start(Arc::new(|| {}));
        handle.set_materials(vec![MaterialSource {
            key: "i:1".into(),
            name: "deck.pptx".into(),
            path: file,
        }]);
        let (mut ctrl_rx, _data_rx, _cancel_rx) = agent_online(&handle);
        let first = recv_tokio(&mut ctrl_rx, Duration::from_secs(5)).expect("FileOffer");
        let first_id = match first {
            ControllerToAgent::FileOffer { transfer_id, .. } => transfer_id,
            other => panic!("ожидался FileOffer: {other:?}"),
        };
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::OfferResult {
                transfer_id: first_id,
                result: FileOfferResult::Rejected("кэш заполнен".into()),
            },
        });
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let snap = handle.snapshot();
            let st = snap.files.get("i:1").expect("material");
            if st.failed == 1 && snap.errors > 0 {
                break;
            }
            assert!(Instant::now() < deadline, "ошибка не появилась: {snap:?}");
            std::thread::sleep(Duration::from_millis(10));
        }
        handle.retry();
        let second = recv_tokio(&mut ctrl_rx, Duration::from_secs(5)).expect("повторный FileOffer");
        let second_id = match second {
            ControllerToAgent::FileOffer { transfer_id, .. } => transfer_id,
            other => panic!("ожидался FileOffer: {other:?}"),
        };
        assert_ne!(second_id, first_id);
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::OfferResult {
                transfer_id: second_id,
                result: FileOfferResult::Cached,
            },
        });
        let snap = wait_ready(&handle, "i:1", 1);
        assert_eq!(snap.errors, 0);
        // Повторное нажатие не должно предлагать уже готовый материал.
        handle.retry();
        assert!(recv_tokio(&mut ctrl_rx, Duration::from_millis(400)).is_none());
        let _ = handle.stop_async();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(windows)]
    #[test]
    fn local_read_failure_cancels_agent_and_next_transfer_works() {
        use std::os::windows::fs::OpenOptionsExt as _;
        let root = scratch("local_fail_cancel");
        let a = root.join("a.mp4");
        let b = root.join("b.pdf");
        let a_data = b"source a payload".to_vec();
        let b_data = b"source b payload".to_vec();
        std::fs::write(&a, &a_data).unwrap();
        std::fs::write(&b, &b_data).unwrap();
        let handle = Handle::start(Arc::new(|| {}));
        handle.set_materials(vec![
            MaterialSource { key: "i:1".into(), name: "a.mp4".into(), path: a.clone() },
            MaterialSource { key: "i:2".into(), name: "b.pdf".into(), path: b.clone() },
        ]);
        let (mut ctrl_rx, _data_rx, mut cancel_rx) = agent_online(&handle);
        let first = recv_tokio(&mut ctrl_rx, Duration::from_secs(5)).expect("FileOffer A");
        let (first_id, first_sha) = match first {
            ControllerToAgent::FileOffer { transfer_id, file } => (transfer_id, file.sha256),
            other => panic!("ожидался FileOffer: {other:?}"),
        };
        // Agent уже ответил NeedUpload, но источник нельзя открыть: блокировка
        // с share_mode(0) не меняет размер и mtime файла.
        let lock = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&a)
            .unwrap();
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::OfferResult {
                transfer_id: first_id,
                result: FileOfferResult::NeedUpload,
            },
        });
        let cancel = recv_unbounded(&mut cancel_rx, Duration::from_secs(5)).expect("FileCancel для A");
        assert_eq!(cancel.transfer_id, first_id);
        assert_eq!(cancel.reason, "ошибка Controller при передаче");
        // Agent подтверждает освобождение ресурсов (в протоколе — FileFailed).
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::Failed {
                transfer_id: first_id,
                reason: "передача отменена".into(),
            },
        });
        drop(lock);
        // Следующий файл должен начаться без переподключения Agent.
        let (second_id, second_file) = loop {
            match recv_tokio(&mut ctrl_rx, Duration::from_secs(5)) {
                Some(ControllerToAgent::FileOffer { transfer_id, file }) if file.sha256 != first_sha => {
                    break (transfer_id, file);
                }
                Some(_) => continue,
                None => panic!("следующий материал не предложен"),
            }
        };
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::OfferResult {
                transfer_id: second_id,
                result: FileOfferResult::Cached,
            },
        });
        wait_ready(&handle, "i:2", 1);
        assert_eq!(second_file.sha256, crate::fleet::transfer::hex(&Sha256::digest(&b_data)));

        // Повторяем только неудачный A; источник уже доступен.
        handle.retry();
        let (retry_id, retry_file) = loop {
            match recv_tokio(&mut ctrl_rx, Duration::from_secs(5)) {
                Some(ControllerToAgent::FileOffer { transfer_id, file }) if file.sha256 != second_file.sha256 => {
                    break (transfer_id, file);
                }
                Some(_) => continue,
                None => panic!("повторная передача A не началась"),
            }
        };
        assert_eq!(retry_file.sha256, first_sha);
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::OfferResult {
                transfer_id: retry_id,
                result: FileOfferResult::Cached,
            },
        });
        let snap = wait_ready(&handle, "i:1", 1);
        assert_eq!(snap.errors, 0);
        let _ = handle.stop_async();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn retry_while_agent_busy_queues_failed_material() {
        let root = scratch("retry_busy");
        let a = root.join("a.pptx");
        let b = root.join("b.pdf");
        std::fs::write(&a, b"file a").unwrap();
        std::fs::write(&b, b"file b").unwrap();
        let handle = Handle::start(Arc::new(|| {}));
        handle.set_materials(vec![
            MaterialSource { key: "i:1".into(), name: "a.pptx".into(), path: a },
            MaterialSource { key: "i:2".into(), name: "b.pdf".into(), path: b },
        ]);
        let (mut ctrl_rx, _data_rx, _cancel_rx) = agent_online(&handle);
        let a_offer = recv_tokio(&mut ctrl_rx, Duration::from_secs(5)).expect("FileOffer A");
        let (a_id, a_sha) = match a_offer {
            ControllerToAgent::FileOffer { transfer_id, file } => (transfer_id, file.sha256),
            other => panic!("ожидался FileOffer: {other:?}"),
        };
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::OfferResult {
                transfer_id: a_id,
                result: FileOfferResult::Rejected("кэш заполнен".into()),
            },
        });
        let b_offer = recv_tokio(&mut ctrl_rx, Duration::from_secs(5)).expect("FileOffer B");
        let (b_id, b_sha) = match b_offer {
            ControllerToAgent::FileOffer { transfer_id, file } => (transfer_id, file.sha256),
            other => panic!("ожидался FileOffer: {other:?}"),
        };
        assert_ne!(a_sha, b_sha);
        // B ещё активен: повтор A должен встать в ожидание, не отменяя B.
        handle.retry();
        assert!(recv_tokio(&mut ctrl_rx, Duration::from_millis(300)).is_none());
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::OfferResult {
                transfer_id: b_id,
                result: FileOfferResult::Cached,
            },
        });
        wait_ready(&handle, "i:2", 1);
        let a_retry = recv_tokio(&mut ctrl_rx, Duration::from_secs(5)).expect("FileOffer A после B");
        let (a_retry_id, a_retry_sha) = match a_retry {
            ControllerToAgent::FileOffer { transfer_id, file } => (transfer_id, file.sha256),
            other => panic!("ожидался FileOffer: {other:?}"),
        };
        assert_eq!(a_retry_sha, a_sha);
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::OfferResult {
                transfer_id: a_retry_id,
                result: FileOfferResult::Cached,
            },
        });
        let snap = wait_ready(&handle, "i:1", 1);
        assert_eq!(snap.errors, 0);
        assert_eq!(snap.files.get("i:2").unwrap().ready, 1);
        let _ = handle.stop_async();
        let _ = std::fs::remove_dir_all(&root);
    }

    fn agent_online_as(
        handle: &Handle,
        agent_id: &str,
        session_id: u64,
    ) -> (
        tokio::sync::mpsc::Receiver<ControllerToAgent>,
        tokio::sync::mpsc::Receiver<SessionData>,
        tokio::sync::mpsc::UnboundedReceiver<CancelRequest>,
    ) {
        let (ctrl_tx, ctrl_rx) = tokio::sync::mpsc::channel(8);
        let (data_tx, data_rx) = tokio::sync::mpsc::channel(8);
        let (cancel_tx, cancel_rx) = tokio::sync::mpsc::unbounded_channel();
        let (reset_tx, _reset_rx) = tokio::sync::mpsc::unbounded_channel();
        let _ = handle.sender().send(Input::AgentOnline {
            agent_id: agent_id.into(),
            session_id,
            file_transfer: true,
            io: SessionIo { ctrl: ctrl_tx, data: data_tx, cancel: cancel_tx, reset: reset_tx, session_id },
        });
        (ctrl_rx, data_rx, cancel_rx)
    }

    #[test]
    fn new_agent_refreshes_changed_source_for_all_agents() {
        let root = scratch("refresh_on_connect");
        let file = root.join("deck.pptx");
        std::fs::write(&file, b"version one").unwrap();
        let old_sha = crate::fleet::transfer::hex(&Sha256::digest(b"version one"));
        let handle = Handle::start(Arc::new(|| {}));
        handle.set_materials(vec![MaterialSource {
            key: "i:1".into(),
            name: "deck.pptx".into(),
            path: file.clone(),
        }]);
        let (mut ctrl1, _data1, _cancel1) = agent_online_as(&handle, "agent-1", 1);
        let offer1 = recv_tokio(&mut ctrl1, Duration::from_secs(5)).expect("FileOffer v1");
        let id1 = match offer1 {
            ControllerToAgent::FileOffer { transfer_id, .. } => transfer_id,
            other => panic!("ожидался FileOffer: {other:?}"),
        };
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-1".into(),
            session_id: 1,
            response: TransferResponse::OfferResult { transfer_id: id1, result: FileOfferResult::Cached },
        });
        wait_ready(&handle, "i:1", 1);

        // Источник изменился без вызова set_materials; подключается новый Agent.
        std::fs::write(&file, b"version two is longer").unwrap();
        let new_sha = crate::fleet::transfer::hex(&Sha256::digest(b"version two is longer"));
        let (mut ctrl2, _data2, _cancel2) = agent_online_as(&handle, "agent-2", 2);

        let offer_new = recv_tokio(&mut ctrl2, Duration::from_secs(5)).expect("FileOffer v2 agent-2");
        let (id2, sha2) = match offer_new {
            ControllerToAgent::FileOffer { transfer_id, file } => (transfer_id, file.sha256),
            other => panic!("ожидался FileOffer: {other:?}"),
        };
        assert_ne!(sha2, old_sha);
        assert_eq!(sha2, new_sha);
        // Первый Agent тоже должен получить актуальную версию.
        let offer_new1 = recv_tokio(&mut ctrl1, Duration::from_secs(5)).expect("FileOffer v2 agent-1");
        let (id1_new, sha1_new) = match offer_new1 {
            ControllerToAgent::FileOffer { transfer_id, file } => (transfer_id, file.sha256),
            other => panic!("ожидался FileOffer: {other:?}"),
        };
        assert_eq!(sha1_new, new_sha);
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-2".into(),
            session_id: 2,
            response: TransferResponse::OfferResult { transfer_id: id2, result: FileOfferResult::Cached },
        });
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-1".into(),
            session_id: 1,
            response: TransferResponse::OfferResult { transfer_id: id1_new, result: FileOfferResult::Cached },
        });
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let snap = handle.snapshot();
            if snap.files.get("i:1").is_some_and(|f| f.ready == 2 && !f.active) {
                assert_eq!(snap.errors, 0);
                break;
            }
            assert!(Instant::now() < deadline, "актуальная версия не разошлась: {snap:?}");
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = handle.stop_async();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn cached_response_is_rejected_if_source_changed_after_offer() {
        let root = scratch("cached_stale");
        let file = root.join("deck.pptx");
        std::fs::write(&file, b"one").unwrap();
        let old_sha = crate::fleet::transfer::hex(&Sha256::digest(b"one"));
        let handle = Handle::start(Arc::new(|| {}));
        handle.set_materials(vec![MaterialSource {
            key: "i:1".into(),
            name: "deck.pptx".into(),
            path: file.clone(),
        }]);
        let (mut ctrl_rx, _data_rx, _cancel_rx) = agent_online(&handle);
        let offer = recv_tokio(&mut ctrl_rx, Duration::from_secs(5)).expect("FileOffer v1");
        let id = match offer {
            ControllerToAgent::FileOffer { transfer_id, file } => {
                assert_eq!(file.sha256, old_sha);
                transfer_id
            }
            other => panic!("ожидался FileOffer: {other:?}"),
        };
        // Cached приходит уже после изменения источника: старую копию нельзя
        // объявлять готовой для нового содержимого.
        std::fs::write(&file, b"version two is longer").unwrap();
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::OfferResult { transfer_id: id, result: FileOfferResult::Cached },
        });
        let new_sha = crate::fleet::transfer::hex(&Sha256::digest(b"version two is longer"));
        let new_offer = recv_tokio(&mut ctrl_rx, Duration::from_secs(5)).expect("FileOffer v2");
        let (new_id, offered_sha) = match new_offer {
            ControllerToAgent::FileOffer { transfer_id, file } => (transfer_id, file.sha256),
            other => panic!("ожидался FileOffer: {other:?}"),
        };
        assert_eq!(offered_sha, new_sha);
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::OfferResult { transfer_id: new_id, result: FileOfferResult::Cached },
        });
        wait_ready(&handle, "i:1", 1);
        let _ = handle.stop_async();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn source_change_before_upload_cancels_and_rehashes() {
        let root = scratch("source_change");
        let file = root.join("deck.pptx");
        let first = b"first version".to_vec();
        std::fs::write(&file, &first).unwrap();
        let sha1 = crate::fleet::transfer::hex(&Sha256::digest(&first));
        let handle = Handle::start(Arc::new(|| {}));
        handle.set_materials(vec![MaterialSource {
            key: "i:1".into(),
            name: "deck.pptx".into(),
            path: file.clone(),
        }]);
        let (mut ctrl_rx, _data_rx, mut cancel_rx) = agent_online(&handle);
        let offer = recv_tokio(&mut ctrl_rx, Duration::from_secs(5)).expect("FileOffer");
        let (transfer_id, offered_sha) = match offer {
            ControllerToAgent::FileOffer { transfer_id, file } => (transfer_id, file.sha256),
            other => panic!("ожидался FileOffer: {other:?}"),
        };
        assert_eq!(offered_sha, sha1);
        // Источник меняется, пока Agent ещё не подтвердил загрузку.
        let second = b"second version is longer".to_vec();
        std::fs::write(&file, &second).unwrap();
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::OfferResult {
                transfer_id,
                result: FileOfferResult::NeedUpload,
            },
        });
        // FileCancel уходит отдельным неограниченным каналом, затем новое
        // предложение уже с другим SHA-256.
        let cancel = recv_unbounded(&mut cancel_rx, Duration::from_secs(5)).expect("FileCancel");
        assert_eq!(cancel.transfer_id, transfer_id);
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::Failed {
                transfer_id,
                reason: "передача отменена".into(),
            },
        });
        let deadline = Instant::now() + Duration::from_secs(5);
        let (new_id, new_sha) = loop {
            assert!(Instant::now() < deadline, "новое предложение не пришло");
            match recv_tokio(&mut ctrl_rx, Duration::from_secs(1)) {
                Some(ControllerToAgent::FileOffer { transfer_id, file }) => break (transfer_id, file.sha256),
                Some(_) => continue,
                None => panic!("менеджер не пересинхронизировал материал"),
            }
        };
        assert_ne!(new_sha, sha1);
        assert_eq!(new_sha, crate::fleet::transfer::hex(&Sha256::digest(&second)));
        let _ = handle.sender().send(Input::Response {
            agent_id: "agent-test".into(),
            session_id: 7,
            response: TransferResponse::OfferResult {
                transfer_id: new_id,
                result: FileOfferResult::Cached,
            },
        });
        wait_ready(&handle, "i:1", 1);
        let _ = handle.stop_async();
        let _ = std::fs::remove_dir_all(&root);
    }
}
