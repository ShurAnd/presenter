//! Постоянный реестр доверенных устройств и приглашений на регистрацию.
//!
//! Секреты устройств хранятся только DPAPI-blob. Приглашение хранит лишь
//! SHA-256 хеш временного токена. Pending-запросы живут ограниченное время в
//! памяти Controller и не блокируют доверенные подключения.

use crate::auth;
use crate::enrollment::{now_unix, token_hash};
use crate::protocol::AgentCapabilities;
use presentator_diagnostics::jlog;
use presentator_core::SecretProtector;
use presentator_storage::ports::FileLockProvider;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const TRUST_FORMAT: &str = "presentator-fleet-trust";
/// 2 — EnrollmentId в доверенной записи, состояние принудительного
/// отключения и ограниченные tombstone-записи удалённых устройств.
/// Файлы версии 1 читаются и мигрируют.
pub const TRUST_FORMAT_VERSION: u32 = 2;
pub const MAX_TRUSTED: usize = 512;
pub const MAX_INVITES: usize = 128;
pub const MAX_PENDING: usize = 128;
pub const MAX_REMOVED: usize = 512;
pub const MAX_EXPIRED_ATTEMPTS: usize = 512;
pub const PENDING_TTL: Duration = Duration::from_secs(10 * 60);

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Invite {
    pub id: String,
    pub name: String,
    pub token_hash: String,
    pub issued_at: u64,
    /// `None` — бессрочное приглашение. Старые файлы с числом читаются как Some.
    #[serde(default)]
    pub expires_at: Option<u64>,
    pub max_registrations: u32,
    /// Историческое поле совместимости. Лимит считается по фактическому
    /// реестру доверия, а не по этому счётчику.
    #[serde(default)]
    pub used: u32,
    /// Историческое поле. Текущая политика задаётся ControllerSettings.
    #[serde(default)]
    pub require_approval: bool,
    pub revoked: bool,
    #[serde(default)]
    pub expected_agents: Vec<String>,
    #[serde(default)]
    pub lab: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TrustedDevice {
    pub agent_id: String,
    /// Эффективное отображаемое имя: `operator_name`, если оно задано, иначе
    /// последнее имя, полученное от Agent.
    pub name: String,
    /// Последнее имя, которое сообщил сам Agent. Отделено от пользовательского
    /// переименования, чтобы обычное переподключение обновляло отображение.
    #[serde(default)]
    pub agent_name: String,
    /// Явное имя, присвоенное оператором Controller. `None` — не переименовывал.
    #[serde(default)]
    pub operator_name: Option<String>,
    pub controller_id: String,
    pub secret_blob: String,
    /// Приглашение, по которому устройство занимает место в лимите.
    /// Пусто для записей, мигрированных из версии 1: принадлежность неизвестна.
    #[serde(default)]
    pub enrollment_id: String,
    /// Оператор нажал «Отключить». Автоматическое подключение запрещено до
    /// явного Connect (`Hello.manual = true`).
    #[serde(default)]
    pub operator_disconnected: bool,
    /// Поколение доверия. Меняется при удалении/повторной регистрации; старая
    /// незавершённая авторизация не должна примениться к новой записи.
    #[serde(default)]
    pub generation: u64,
    /// Историческое состояние; новые блокировки не используются.
    #[serde(default)]
    pub blocked: bool,
    pub registered_at: u64,
    pub last_connected: u64,
    pub computer: String,
    pub app_version: String,
    pub os_version: String,
    pub arch: String,
    pub primary_screen: String,
    pub capabilities: AgentCapabilities,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RemovedAgent {
    pub agent_id: String,
    pub removed_at: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RevokedAgent {
    pub agent_id: String,
    pub revoked_at: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RejectedAgent {
    pub agent_id: String,
    pub invite_id: String,
    pub rejected_at: u64,
    pub reason: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TrustFile {
    pub format: String,
    pub format_version: u32,
    pub controller_id: String,
    #[serde(default)]
    pub invites: Vec<Invite>,
    #[serde(default)]
    pub devices: Vec<TrustedDevice>,
    /// Ограниченная история удалённых AgentId. Не даёт старой автоматической
    /// попытке восстановить доверие; явный Connect её снимает.
    #[serde(default)]
    pub removed_agents: Vec<RemovedAgent>,
    /// Монотонное поколение доверия; 0 допустимо для старых записей.
    #[serde(default)]
    pub next_generation: u64,
    /// Поля версии 1; читаются для миграции и больше не используются.
    #[serde(default)]
    pub revoked_agents: Vec<RevokedAgent>,
    #[serde(default)]
    pub rejected_agents: Vec<RejectedAgent>,
}

impl TrustFile {
    fn new(controller_id: &str) -> Self {
        Self {
            format: TRUST_FORMAT.into(),
            format_version: TRUST_FORMAT_VERSION,
            controller_id: controller_id.into(),
            invites: Vec::new(),
            devices: Vec::new(),
            removed_agents: Vec::new(),
            next_generation: 0,
            revoked_agents: Vec::new(),
            rejected_agents: Vec::new(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct PendingDevice {
    pub request_id: String,
    pub code: String,
    pub invite_id: String,
    pub invite_name: String,
    pub agent_id: String,
    pub name: String,
    pub address: String,
    pub computer: String,
    pub app_version: String,
    pub os_version: String,
    pub arch: String,
    pub primary_screen: String,
    pub capabilities: AgentCapabilities,
    pub requested_at: u64,
    pub expires_at: u64,
    pub secret: String,
}

impl PendingDevice {
    pub fn summary(&self) -> PendingSummary {
        PendingSummary {
            request_id: self.request_id.clone(),
            code: self.code.clone(),
            invite_id: self.invite_id.clone(),
            invite_name: self.invite_name.clone(),
            agent_id: self.agent_id.clone(),
            name: self.name.clone(),
            address: self.address.clone(),
            computer: self.computer.clone(),
            app_version: self.app_version.clone(),
            os_version: self.os_version.clone(),
            arch: self.arch.clone(),
            primary_screen: self.primary_screen.clone(),
            capabilities: self.capabilities.clone(),
            requested_at: self.requested_at,
            expires_at: self.expires_at,
        }
    }
}

#[derive(Clone, Debug)]
pub struct PendingSummary {
    pub request_id: String,
    pub code: String,
    pub invite_id: String,
    pub invite_name: String,
    pub agent_id: String,
    pub name: String,
    pub address: String,
    pub computer: String,
    pub app_version: String,
    pub os_version: String,
    pub arch: String,
    pub primary_screen: String,
    pub capabilities: AgentCapabilities,
    pub requested_at: u64,
    pub expires_at: u64,
}

#[derive(Clone, Debug)]
pub struct InviteSummary {
    pub id: String,
    pub name: String,
    pub issued_at: u64,
    pub expires_at: Option<u64>,
    pub max_registrations: u32,
    /// Сколько устройств сейчас занимает места по этому приглашению.
    pub used: u32,
    pub pending: usize,
    pub require_approval: bool,
    pub revoked: bool,
    pub lab: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InviteState {
    Active,
    /// Приглашение действует, но все места заняты. После удаления устройства
    /// снова появится свободное место; автоматической очистке не подлежит.
    Full,
    Expired,
    Revoked,
}

impl InviteState {
    pub fn label(self) -> &'static str {
        match self {
            InviteState::Active => "действует",
            InviteState::Full => "действует, места заняты",
            InviteState::Expired => "истекло",
            InviteState::Revoked => "аннулировано",
        }
    }
}

#[derive(Clone, Debug)]
pub struct TrustedSummary {
    pub agent_id: String,
    pub name: String,
    pub agent_name: String,
    pub operator_name: Option<String>,
    pub enrollment_id: String,
    pub generation: u64,
    pub operator_disconnected: bool,
    pub blocked: bool,
    pub registered_at: u64,
    pub last_connected: u64,
    pub computer: String,
    pub app_version: String,
    pub os_version: String,
    pub primary_screen: String,
}

impl TrustedDevice {
    pub fn summary(&self) -> TrustedSummary {
        TrustedSummary {
            agent_id: self.agent_id.clone(),
            name: self.name.clone(),
            agent_name: self.agent_name.clone(),
            operator_name: self.operator_name.clone(),
            enrollment_id: self.enrollment_id.clone(),
            generation: self.generation,
            operator_disconnected: self.operator_disconnected,
            blocked: self.blocked,
            registered_at: self.registered_at,
            last_connected: self.last_connected,
            computer: self.computer.clone(),
            app_version: self.app_version.clone(),
            os_version: self.os_version.clone(),
            primary_screen: self.primary_screen.clone(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct EnrollmentAttempt {
    pub agent_id: String,
    pub name: String,
    pub address: String,
    pub computer: String,
    pub app_version: String,
    pub os_version: String,
    pub arch: String,
    pub primary_screen: String,
    pub capabilities: AgentCapabilities,
    pub invite_token: String,
    pub secret: String,
}

#[derive(Debug)]
pub enum EnrollmentFailure {
    InvalidToken,
    Expired,
    Revoked,
    Limit,
    AlreadyRegistered,
    Blocked,
    TooManyPending,
    ExpectedDevice,
    OperatorDisconnected,
    DeviceRemoved,
    AttemptExpired,
    BadRequest(String),
}

impl EnrollmentFailure {
    pub fn label(&self) -> &'static str {
        match self {
            EnrollmentFailure::InvalidToken => "неверный или неизвестный ключ регистрации",
            EnrollmentFailure::Expired => "срок действия приглашения истёк",
            EnrollmentFailure::Revoked => "приглашение отозвано",
            EnrollmentFailure::Limit => "исчерпан лимит регистраций приглашения",
            EnrollmentFailure::AlreadyRegistered => "AgentId уже зарегистрирован с другим секретом",
            EnrollmentFailure::Blocked => "устройство заблокировано",
            EnrollmentFailure::TooManyPending => "слишком много ожидающих регистраций",
            EnrollmentFailure::ExpectedDevice => "лабораторное приглашение ожидает другое устройство",
            EnrollmentFailure::OperatorDisconnected => "устройство отключено оператором; требуется явное подключение",
            EnrollmentFailure::DeviceRemoved => "устройство удалено; требуется явная повторная регистрация",
            EnrollmentFailure::AttemptExpired => {
                "Время ожидания разрешения истекло. Нажмите «Подключиться», чтобы отправить новый запрос"
            }
            EnrollmentFailure::BadRequest(_) => "некорректный запрос регистрации",
        }
    }
}

#[derive(Debug)]
#[allow(clippy::large_enum_variant)]
pub enum EnrollmentDecision {
    Pending(PendingSummary),
    Accepted { already_trusted: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionState {
    Allowed,
    OperatorDisconnected,
    Removed,
    Missing,
}

#[derive(Debug)]
pub enum AuthCheck {
    Trusted(TrustedSummary),
    Pending { request_id: String, code: String },
    Blocked,
    OperatorDisconnected,
    Removed,
    InvalidSecret,
    Unknown,
}

#[derive(Clone, Debug)]
struct ExpiredAttempt {
    agent_id: String,
    invite_id: String,
    request_id: String,
}

#[derive(Clone)]
struct Inner {
    file: TrustFile,
    pending: Vec<PendingDevice>,
    /// Короткая runtime-история последних истёкших попыток. Ограничена, чтобы
    /// автоматический backoff не создавал новый pending по тому же приглашению.
    expired_attempts: Vec<ExpiredAttempt>,
}

pub struct SecurityStore {
    path: PathBuf,
    inner: Mutex<Inner>,
    secrets: Arc<dyn SecretProtector>,
    locks: Arc<dyn FileLockProvider>,
    #[cfg(any(test, debug_assertions))]
    fail_next_save: std::sync::atomic::AtomicBool,
    #[cfg(any(test, debug_assertions))]
    enroll_calls: std::sync::atomic::AtomicUsize,
}

fn push_removed(file: &mut TrustFile, agent_id: &str, at: u64) {
    if file.removed_agents.iter().any(|r| r.agent_id == agent_id) {
        return;
    }
    file.removed_agents.push(RemovedAgent { agent_id: agent_id.into(), removed_at: at });
    if file.removed_agents.len() > MAX_REMOVED {
        let excess = file.removed_agents.len() - MAX_REMOVED;
        file.removed_agents.drain(0..excess);
    }
}

/// Миграция реестра версии 1. Старые блокировки/отзывы не становятся
/// доверенными: такие устройства удаляются из активного реестра и получают
/// ограниченный tombstone. Привязка к приглашению у старых записей неизвестна,
/// поэтому она не угадывается.
fn migrate_v1(file: &mut TrustFile) {
    let now = now_unix();
    let blocked: Vec<String> = file
        .devices
        .iter()
        .filter(|d| d.blocked)
        .map(|d| d.agent_id.clone())
        .collect();
    for id in blocked {
        push_removed(file, &id, now);
    }
    file.devices.retain(|d| !d.blocked);
    let revoked: Vec<String> = file.revoked_agents.iter().map(|r| r.agent_id.clone()).collect();
    for id in revoked {
        file.devices.retain(|d| d.agent_id != id);
        push_removed(file, &id, now);
    }
    let rejected: Vec<String> = file.rejected_agents.iter().map(|r| r.agent_id.clone()).collect();
    for id in rejected {
        push_removed(file, &id, now);
    }
    // У приглашений версии 1 счётчик `used` исторический, а привязки
    // устройств к приглашению нет. Чтобы не расширить старый лимит, уменьшаем
    // max на исторически использованное число. Освобождение этих мест при
    // удалении старых устройств невозможно восстановить достоверно.
    for invite in &mut file.invites {
        if invite.used > 0 {
            invite.max_registrations = invite.max_registrations.saturating_sub(invite.used);
            invite.used = 0;
        }
    }
    file.revoked_agents.clear();
    file.rejected_agents.clear();
    file.format_version = TRUST_FORMAT_VERSION;
}

fn accept_inner(
    inner: &mut Inner,
    pending: PendingDevice,
    invite: &Invite,
    name_override: Option<String>,
    secrets: &dyn SecretProtector,
) -> Result<TrustedSummary, String> {
    let now = now_unix();
    if inner.file.devices.len() >= MAX_TRUSTED
        && !inner.file.devices.iter().any(|d| d.agent_id == pending.agent_id)
    {
        return Err("достигнут предел числа доверенных устройств".into());
    }
    let secret_blob = secrets.protect(&pending.secret)?;
    let generation = inner.file.next_generation.saturating_add(1);
    inner.file.next_generation = generation;
    let operator_name = name_override.map(|n| n.trim().to_string()).filter(|n| !n.is_empty());
    let agent_name = pending.name;
    let device = TrustedDevice {
        agent_id: pending.agent_id.clone(),
        name: operator_name.clone().unwrap_or_else(|| agent_name.clone()),
        agent_name,
        operator_name,
        controller_id: inner.file.controller_id.clone(),
        secret_blob,
        enrollment_id: invite.id.clone(),
        operator_disconnected: false,
        generation,
        blocked: false,
        registered_at: now,
        last_connected: now,
        computer: pending.computer,
        app_version: pending.app_version,
        os_version: pending.os_version,
        arch: pending.arch,
        primary_screen: pending.primary_screen,
        capabilities: pending.capabilities,
    };
    if let Some(old) = inner.file.devices.iter_mut().find(|d| d.agent_id == device.agent_id) {
        *old = device.clone();
    } else {
        inner.file.devices.push(device.clone());
    }
    inner.pending.retain(|p| p.request_id != pending.request_id);
    jlog!("[FleetTrust] Устройство зарегистрировано: {} ({})", device.agent_id, device.name);
    Ok(device.summary())
}

impl SecurityStore {
    pub fn load(
        path: &Path,
        controller_id: &str,
        secrets: Arc<dyn SecretProtector>,
        locks: Arc<dyn FileLockProvider>,
    ) -> Result<Arc<Self>, String> {
        let mut file = if path.exists() {
            let text = std::fs::read_to_string(path)
                .map_err(|e| format!("реестр доверия недоступен: {e}"))?;
            let mut parsed: TrustFile = serde_json::from_str(&text)
                .map_err(|e| format!("реестр доверия повреждён: {e}"))?;
            if parsed.format != TRUST_FORMAT || !(1..=TRUST_FORMAT_VERSION).contains(&parsed.format_version) {
                return Err("неизвестный формат реестра доверия".into());
            }
            if parsed.format_version < TRUST_FORMAT_VERSION {
                migrate_v1(&mut parsed);
            }
            parsed
        } else {
            TrustFile::new(controller_id)
        };
        if file.controller_id != controller_id {
            return Err("реестр доверия принадлежит другому ControllerId; используйте явный сброс".into());
        }
        // Runtime pending is intentionally not persisted.
        file.invites.retain(|i| !i.id.is_empty());
        let revoked_before = file.invites.len();
        file.invites.retain(|i| !i.revoked);
        let removed_revoked = revoked_before.saturating_sub(file.invites.len());
        for d in &mut file.devices {
            if d.agent_name.trim().is_empty() {
                // Старый формат не различал автоматическое и пользовательское
                // имя. Считаем сохранённое имя последним именем Agent, чтобы
                // исправить устаревшее отображение; явное имя оператора,
                // заданное после миграции, хранится отдельно.
                d.agent_name = d.name.clone();
            }
            if d.operator_name.as_deref().is_some_and(|n| n.trim().is_empty()) {
                d.operator_name = None;
            }
        }
        if removed_revoked > 0 {
            // Удаление аннулированных приглашений — часть транзакционной
            // загрузки: ошибка записи не должна оставлять скрытое расхождение.
            let text = serde_json::to_string_pretty(&file)
                .map_err(|e| format!("реестр доверия не сериализован: {e}"))?;
            let _lock = locks.acquire(path)?;
            presentator_storage::config::write_atomic(path, &text)
                .map_err(|e| format!("не удалось сохранить миграцию реестра: {e}"))?;
            jlog!("[FleetTrust] Удалено аннулированных приглашений при миграции: {removed_revoked}");
        }
        let max_generation = file.devices.iter().map(|d| d.generation).max().unwrap_or(0);
        file.next_generation = file.next_generation.max(max_generation);
        Ok(Arc::new(Self {
            path: path.to_path_buf(),
            inner: Mutex::new(Inner { file, pending: Vec::new(), expired_attempts: Vec::new() }),
            secrets,
            locks,
            #[cfg(any(test, debug_assertions))]
            fail_next_save: std::sync::atomic::AtomicBool::new(false),
            #[cfg(any(test, debug_assertions))]
            enroll_calls: std::sync::atomic::AtomicUsize::new(0),
        }))
    }

    /// Создать новый пустой реестр на диске. Используется только при явном
    /// восстановлении повреждённой идентичности вместе с новым ControllerId.
    pub fn create_empty(
        path: &Path,
        controller_id: &str,
        locks: &dyn FileLockProvider,
    ) -> Result<(), String> {
        let text = serde_json::to_string_pretty(&TrustFile::new(controller_id)).map_err(|e| e.to_string())?;
        let _lock = locks.acquire(path)?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        presentator_storage::config::write_atomic(path, &text).map_err(|e| e.to_string())
    }

    #[cfg(any(test, debug_assertions))]
    pub fn new_in_memory(
        controller_id: &str,
        secrets: Arc<dyn SecretProtector>,
        locks: Arc<dyn FileLockProvider>,
    ) -> Arc<Self> {
        Arc::new(Self {
            path: PathBuf::new(),
            inner: Mutex::new(Inner {
                file: TrustFile::new(controller_id),
                pending: Vec::new(),
                expired_attempts: Vec::new(),
            }),
            secrets,
            locks,
            fail_next_save: std::sync::atomic::AtomicBool::new(false),
            enroll_calls: std::sync::atomic::AtomicUsize::new(0),
        })
    }

    #[cfg(any(test, debug_assertions))]
    pub fn inject_save_failure(&self) {
        self.fail_next_save.store(true, std::sync::atomic::Ordering::SeqCst);
    }

    #[cfg(any(test, debug_assertions))]
    pub fn enroll_calls(&self) -> usize {
        self.enroll_calls.load(std::sync::atomic::Ordering::SeqCst)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn save_locked(&self, inner: &Inner) -> Result<(), String> {
        #[cfg(any(test, debug_assertions))]
        if self.fail_next_save.swap(false, std::sync::atomic::Ordering::SeqCst) {
            return Err("тестовая ошибка сохранения реестра доверия".into());
        }
        if self.path.as_os_str().is_empty() {
            return Ok(());
        }
        let text = serde_json::to_string_pretty(&inner.file).map_err(|e| e.to_string())?;
        let _lock = self.locks.acquire(&self.path)?;
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        presentator_storage::config::write_atomic(&self.path, &text).map_err(|e| e.to_string())
    }

    /// Подготовить, сохранить и только затем опубликовать новое состояние.
    fn commit_locked(&self, current: &mut Inner, next: Inner) -> Result<(), String> {
        self.save_locked(&next)?;
        *current = next;
        Ok(())
    }

    fn cleanup_locked(inner: &mut Inner, now: u64) {
        let mut expired = Vec::new();
        inner.pending.retain(|p| {
            if now < p.expires_at {
                true
            } else {
                expired.push((p.agent_id.clone(), p.invite_id.clone(), p.request_id.clone()));
                false
            }
        });
        for (agent_id, invite_id, request_id) in expired {
            if !inner
                .expired_attempts
                .iter()
                .any(|e| e.agent_id == agent_id && e.request_id == request_id)
            {
                inner.expired_attempts.push(ExpiredAttempt {
                    agent_id,
                    invite_id,
                    request_id,
                });
            }
        }
        if inner.expired_attempts.len() > MAX_EXPIRED_ATTEMPTS {
            let excess = inner.expired_attempts.len() - MAX_EXPIRED_ATTEMPTS;
            inner.expired_attempts.drain(0..excess);
        }
        if inner.file.removed_agents.len() > MAX_REMOVED {
            let excess = inner.file.removed_agents.len() - MAX_REMOVED;
            inner.file.removed_agents.drain(0..excess);
        }
    }

    fn registered_for_invite(inner: &Inner, invite_id: &str) -> u32 {
        inner
            .file
            .devices
            .iter()
            .filter(|d| d.enrollment_id == invite_id)
            .count() as u32
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_invite(
        &self,
        name: &str,
        expires_at: Option<u64>,
        max_registrations: u32,
        require_approval: bool,
        expected_agents: Vec<String>,
        lab: bool,
    ) -> Result<(InviteSummary, String), String> {
        let now = now_unix();
        if expires_at.is_some_and(|e| e <= now) {
            return Err("срок действия приглашения уже истёк".into());
        }
        if !(1..=10_000).contains(&max_registrations) {
            return Err("некорректный лимит регистраций".into());
        }
        let token = auth::generate_secret();
        let invite = Invite {
            id: auth::generate_agent_id(),
            name: if name.trim().is_empty() { "Приглашение".into() } else { name.trim().into() },
            token_hash: token_hash(&token),
            issued_at: now,
            expires_at,
            max_registrations,
            used: 0,
            require_approval,
            revoked: false,
            expected_agents,
            lab,
        };
        let mut g = self.lock();
        let mut next = g.clone();
        Self::cleanup_locked(&mut next, now);
        if next.file.invites.len() >= MAX_INVITES {
            // Сначала освобождаем место за счёт старых неактивных приглашений.
            let mut removable: Vec<(usize, u64)> = next
                .file
                .invites
                .iter()
                .enumerate()
                .filter(|(_, i)| i.revoked || i.expires_at.is_some_and(|e| now >= e))
                .map(|(idx, i)| (idx, i.issued_at))
                .collect();
            removable.sort_by_key(|(_, at)| *at);
            for (idx, _) in removable.into_iter().take(next.file.invites.len() - MAX_INVITES + 1).rev() {
                next.file.invites.remove(idx);
            }
            if next.file.invites.len() >= MAX_INVITES {
                return Err(
                    "Достигнут предел количества приглашений. Аннулируйте ненужное приглашение перед созданием нового"
                        .into(),
                );
            }
        }
        next.file.invites.push(invite.clone());
        let summary = self.invite_summary_locked(&next, &invite);
        self.commit_locked(&mut g, next)?;
        jlog!("[FleetTrust] Создано приглашение {} ({})", invite.id, invite.name);
        Ok((summary, token))
    }

    fn invite_summary_locked(&self, inner: &Inner, invite: &Invite) -> InviteSummary {
        let pending = inner.pending.iter().filter(|p| p.invite_id == invite.id).count();
        InviteSummary {
            id: invite.id.clone(),
            name: invite.name.clone(),
            issued_at: invite.issued_at,
            expires_at: invite.expires_at,
            max_registrations: invite.max_registrations,
            used: Self::registered_for_invite(inner, &invite.id),
            pending,
            require_approval: invite.require_approval,
            revoked: invite.revoked,
            lab: invite.lab,
        }
    }

    pub fn invites(&self) -> Vec<InviteSummary> {
        let g = self.lock();
        g.file.invites.iter().map(|i| self.invite_summary_locked(&g, i)).collect()
    }

    pub fn invite_state(&self, invite: &InviteSummary) -> InviteState {
        let now = now_unix();
        if invite.revoked {
            InviteState::Revoked
        } else if invite.expires_at.is_some_and(|e| now >= e) {
            InviteState::Expired
        } else if invite.used >= invite.max_registrations {
            InviteState::Full
        } else {
            InviteState::Active
        }
    }

    pub fn revoke_invite(&self, invite_id: &str) -> Result<(), String> {
        let mut g = self.lock();
        let mut next = g.clone();
        if !next.file.invites.iter().any(|i| i.id == invite_id) {
            return Err("приглашение не найдено".into());
        }
        // Аннулирование окончательное: запись удаляется из реестра, поэтому
        // старый файл и токен больше не могут создать регистрацию.
        next.file.invites.retain(|i| i.id != invite_id);
        next.pending.retain(|p| p.invite_id != invite_id);
        self.commit_locked(&mut g, next)?;
        jlog!("[FleetTrust] Приглашение аннулировано и удалено: {invite_id}");
        Ok(())
    }

    /// Удалить вспомогательное лабораторное приглашение после завершения
    /// процесса. Рабочие приглашения не затрагиваются.
    pub fn delete_lab_invite(&self, invite_id: &str) -> Result<(), String> {
        if invite_id.is_empty() {
            return Ok(());
        }
        let mut g = self.lock();
        if !g.file.invites.iter().any(|i| i.id == invite_id && i.lab) {
            return Ok(());
        }
        let mut next = g.clone();
        next.file.invites.retain(|i| i.id != invite_id || !i.lab);
        next.pending.retain(|p| p.invite_id != invite_id);
        self.commit_locked(&mut g, next)?;
        Ok(())
    }

    pub fn invite_exists(&self, invite_id: &str) -> bool {
        !invite_id.is_empty() && self.lock().file.invites.iter().any(|i| i.id == invite_id)
    }

    /// Удалить прежние вспомогательные приглашения конкретного лабораторного
    /// агента перед новым запуском. Рабочие приглашения не затрагиваются.
    pub fn delete_lab_invites_for_agent(&self, agent_id: &str) -> Result<(), String> {
        let mut g = self.lock();
        let removed: std::collections::HashSet<String> = g
            .file
            .invites
            .iter()
            .filter(|i| i.lab && i.expected_agents.iter().any(|a| a == agent_id))
            .map(|i| i.id.clone())
            .collect();
        if removed.is_empty() {
            return Ok(());
        }
        let mut next = g.clone();
        next.file.invites.retain(|i| !removed.contains(&i.id));
        next.pending.retain(|p| !removed.contains(&p.invite_id));
        self.commit_locked(&mut g, next)
    }

    /// Штатное завершение Controller: удалить все вспомогательные лабораторные
    /// приглашения. Рабочие приглашения и доверенные агенты не затрагиваются.
    pub fn delete_all_lab_invites(&self) -> Result<(), String> {
        let mut g = self.lock();
        if !g.file.invites.iter().any(|i| i.lab) {
            return Ok(());
        }
        let mut next = g.clone();
        let removed: std::collections::HashSet<String> = next
            .file
            .invites
            .iter()
            .filter(|i| i.lab)
            .map(|i| i.id.clone())
            .collect();
        next.file.invites.retain(|i| !i.lab);
        next.pending.retain(|p| !removed.contains(&p.invite_id));
        self.commit_locked(&mut g, next)
    }

    pub fn revoke_all_invites(&self) -> Result<(), String> {
        let mut g = self.lock();
        let mut next = g.clone();
        let count = next.file.invites.len();
        next.file.invites.clear();
        next.pending.clear();
        self.commit_locked(&mut g, next)?;
        jlog!("[FleetTrust] Все приглашения аннулированы и удалены: {count}");
        Ok(())
    }

    /// Удалить приглашение, созданное для неудавшегося экспорта. Ошибка
    /// сохранения не скрывается и не публикует частичное состояние.
    pub fn remove_invite(&self, invite_id: &str) -> Result<(), String> {
        let mut g = self.lock();
        let mut next = g.clone();
        next.file.invites.retain(|i| i.id != invite_id);
        next.pending.retain(|p| p.invite_id != invite_id);
        self.commit_locked(&mut g, next)
    }

    pub fn enroll(
        &self,
        attempt: EnrollmentAttempt,
        manual_policy: bool,
        manual_request: bool,
    ) -> Result<EnrollmentDecision, EnrollmentFailure> {
        #[cfg(any(test, debug_assertions))]
        self.enroll_calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if attempt.agent_id.trim().is_empty() || attempt.secret.len() < 32 || attempt.invite_token.len() < 16 {
            return Err(EnrollmentFailure::BadRequest("некорректные обязательные поля".into()));
        }
        let now = now_unix();
        let mut g = self.lock();
        let mut next = g.clone();
        Self::cleanup_locked(&mut next, now);
        // Восстановление после потери ответа: уже сохранённое доверие имеет
        // приоритет над сроком приглашения. Секрет проверяется constant-time.
        if let Some(device) = next.file.devices.iter().find(|d| d.agent_id == attempt.agent_id) {
            if device.blocked {
                return Err(EnrollmentFailure::Blocked);
            }
            let stored = self.secrets.unprotect(&device.secret_blob)
                .map_err(|_| EnrollmentFailure::BadRequest("секрет устройства недоступен".into()))?;
            if !auth::constant_time_eq(stored.as_bytes(), attempt.secret.as_bytes()) {
                return Err(EnrollmentFailure::AlreadyRegistered);
            }
            if device.operator_disconnected && !manual_request {
                return Err(EnrollmentFailure::OperatorDisconnected);
            }
            if manual_request {
                if let Some(d) = next.file.devices.iter_mut().find(|d| d.agent_id == attempt.agent_id) {
                    d.operator_disconnected = false;
                    d.last_connected = now;
                }
                self.commit_locked(&mut g, next).map_err(EnrollmentFailure::BadRequest)?;
            }
            return Ok(EnrollmentDecision::Accepted { already_trusted: true });
        }
        if next.file.removed_agents.iter().any(|r| r.agent_id == attempt.agent_id) {
            if !manual_request {
                return Err(EnrollmentFailure::DeviceRemoved);
            }
            // Явный Connect снимает tombstone и разрешает новую регистрацию.
            next.file.removed_agents.retain(|r| r.agent_id != attempt.agent_id);
        }
        let hash = token_hash(&attempt.invite_token);
        let invite = next.file.invites.iter().find(|i| i.token_hash == hash).cloned();
        let Some(invite) = invite else { return Err(EnrollmentFailure::InvalidToken) };
        if invite.revoked {
            return Err(EnrollmentFailure::Revoked);
        }
        if invite.expires_at.is_some_and(|e| now >= e) {
            return Err(EnrollmentFailure::Expired);
        }
        if !invite.expected_agents.is_empty() && !invite.expected_agents.iter().any(|id| id == &attempt.agent_id) {
            return Err(EnrollmentFailure::ExpectedDevice);
        }
        if let Some(expired) = next
            .expired_attempts
            .iter()
            .find(|e| e.agent_id == attempt.agent_id && e.invite_id == invite.id)
            .cloned()
        {
            if !manual_request {
                return Err(EnrollmentFailure::AttemptExpired);
            }
            // Новый явный Connect — новая попытка; старая больше не блокирует.
            next.expired_attempts
                .retain(|e| !(e.agent_id == expired.agent_id && e.request_id == expired.request_id));
        }
        if let Some(pending) = next.pending.iter().find(|p| p.agent_id == attempt.agent_id) {
            if pending.invite_id == invite.id && auth::constant_time_eq(pending.secret.as_bytes(), attempt.secret.as_bytes()) {
                return Ok(EnrollmentDecision::Pending(pending.summary()));
            }
            return Err(EnrollmentFailure::AlreadyRegistered);
        }
        let registered = Self::registered_for_invite(&next, &invite.id);
        let pending_for_invite = next.pending.iter().filter(|p| p.invite_id == invite.id).count() as u32;
        if registered.saturating_add(pending_for_invite) >= invite.max_registrations {
            return Err(EnrollmentFailure::Limit);
        }
        if next.pending.len() >= MAX_PENDING {
            return Err(EnrollmentFailure::TooManyPending);
        }
        let pending = PendingDevice {
            request_id: auth::generate_agent_id(),
            code: format!(
                "{:06}",
                (u32::from(auth::random_bytes(4)[0]) * 65536
                    + u32::from(auth::random_bytes(4)[1]) * 256
                    + u32::from(auth::random_bytes(4)[2]))
                    % 1_000_000
            ),
            invite_id: invite.id.clone(),
            invite_name: invite.name.clone(),
            agent_id: attempt.agent_id.clone(),
            name: attempt.name.clone(),
            address: attempt.address.clone(),
            computer: attempt.computer,
            app_version: attempt.app_version,
            os_version: attempt.os_version,
            arch: attempt.arch,
            primary_screen: attempt.primary_screen,
            capabilities: attempt.capabilities,
            requested_at: now,
            expires_at: now.saturating_add(PENDING_TTL.as_secs()),
            secret: attempt.secret.clone(),
        };
        if manual_policy {
            let summary = pending.summary();
            next.pending.push(pending);
            self.commit_locked(&mut g, next).map_err(EnrollmentFailure::BadRequest)?;
            jlog!("[FleetTrust] Запрос регистрации {} ожидает подтверждения", summary.agent_id);
            return Ok(EnrollmentDecision::Pending(summary));
        }
        // Автоматическое подтверждение допустимого запроса. Политика берётся
        // из текущих настроек Controller, а не из файла/приглашения.
        accept_inner(&mut next, pending, &invite, None, self.secrets.as_ref()).map_err(EnrollmentFailure::BadRequest)?;
        self.commit_locked(&mut g, next).map_err(EnrollmentFailure::BadRequest)?;
        jlog!("[FleetTrust] Автоматически зарегистрировано устройство {}", attempt.agent_id);
        Ok(EnrollmentDecision::Accepted { already_trusted: false })
    }

    fn validate_pending_for_approval(
        now: u64,
        inner: &Inner,
        request_id: &str,
    ) -> Result<(PendingDevice, Invite), String> {
        let pending = inner
            .pending
            .iter()
            .find(|p| p.request_id == request_id)
            .cloned()
            .ok_or_else(|| "запрос регистрации не найден или истёк".to_string())?;
        let invite = inner
            .file
            .invites
            .iter()
            .find(|i| i.id == pending.invite_id)
            .cloned()
            .ok_or_else(|| "приглашение не найдено".to_string())?;
        if invite.revoked {
            return Err("приглашение аннулировано".into());
        }
        if invite.expires_at.is_some_and(|e| now >= e) {
            return Err("срок действия приглашения истёк".into());
        }
        let registered = SecurityStore::registered_for_invite(inner, &invite.id);
        let pending_for_invite = inner.pending.iter().filter(|p| p.invite_id == invite.id).count() as u32;
        if registered.saturating_add(pending_for_invite) > invite.max_registrations {
            return Err("исчерпан лимит регистраций приглашения".into());
        }
        Ok((pending, invite))
    }

    pub fn approve(&self, request_id: &str, name_override: Option<String>) -> Result<TrustedSummary, String> {
        let now = now_unix();
        let mut g = self.lock();
        let mut next = g.clone();
        Self::cleanup_locked(&mut next, now);
        let (pending, invite) = Self::validate_pending_for_approval(now, &next, request_id)?;
        let summary = accept_inner(&mut next, pending, &invite, name_override, self.secrets.as_ref())?;
        self.commit_locked(&mut g, next)?;
        Ok(summary)
    }

    pub fn approve_all(
        &self,
        request_ids: &[String],
        names: &std::collections::HashMap<String, String>,
    ) -> Result<(usize, Vec<String>), String> {
        let now = now_unix();
        let mut g = self.lock();
        let mut next = g.clone();
        Self::cleanup_locked(&mut next, now);
        let mut approved = 0usize;
        let mut failed = Vec::new();
        for request_id in request_ids {
            let result = Self::validate_pending_for_approval(now, &next, request_id).and_then(|(pending, invite)| {
                let name = names.get(request_id).cloned();
                accept_inner(&mut next, pending, &invite, name, self.secrets.as_ref())
            });
            match result {
                Ok(_) => approved += 1,
                Err(e) => failed.push(format!("{request_id}: {e}")),
            }
        }
        self.commit_locked(&mut g, next)?;
        jlog!("[FleetTrust] Массовое подтверждение: {approved} из {} запросов", approved + failed.len());
        Ok((approved, failed))
    }

    pub fn reject(&self, request_id: &str) -> Result<(), String> {
        let mut g = self.lock();
        let mut next = g.clone();
        let Some(pending) = next.pending.iter().find(|p| p.request_id == request_id).cloned() else {
            return Err("запрос регистрации не найден".into());
        };
        next.pending.retain(|p| p.request_id != request_id);
        // Отклонённый запрос не должен автоматически повторяться: ограниченный
        // tombstone требует явного Connect. Это не постоянная блокировка.
        push_removed(&mut next.file, &pending.agent_id, now_unix());
        self.commit_locked(&mut g, next)?;
        jlog!("[FleetTrust] Запрос регистрации отклонён: {}", pending.agent_id);
        Ok(())
    }

    pub fn pending(&self) -> Vec<PendingSummary> {
        let now = now_unix();
        let mut g = self.lock();
        Self::cleanup_locked(&mut g, now);
        g.pending.iter().map(PendingDevice::summary).collect()
    }

    #[cfg(any(test, debug_assertions))]
    pub fn authenticated(&self, agent_id: &str, secret: &str) -> AuthCheck {
        let now = now_unix();
        let mut g = self.lock();
        Self::cleanup_locked(&mut g, now);
        if let Some(device) = g.file.devices.iter().find(|d| d.agent_id == agent_id) {
            if device.blocked {
                return AuthCheck::Blocked;
            }
            let Ok(stored) = self.secrets.unprotect(&device.secret_blob) else {
                return AuthCheck::InvalidSecret;
            };
            if !auth::constant_time_eq(stored.as_bytes(), secret.as_bytes()) {
                return AuthCheck::InvalidSecret;
            }
            if device.operator_disconnected {
                return AuthCheck::OperatorDisconnected;
            }
            let summary = device.summary();
            if let Some(d) = g.file.devices.iter_mut().find(|d| d.agent_id == agent_id) {
                d.last_connected = now;
            }
            let _ = self.save_locked(&g);
            return AuthCheck::Trusted(summary);
        }
        if let Some(p) = g.pending.iter().find(|p| p.agent_id == agent_id) {
            return AuthCheck::Pending { request_id: p.request_id.clone(), code: p.code.clone() };
        }
        if g.file.removed_agents.iter().any(|r| r.agent_id == agent_id) {
            return AuthCheck::Removed;
        }
        AuthCheck::Unknown
    }

    /// Проверить HMAC-подтверждение индивидуальным секретом устройства.
    /// `manual_request` — явное действие пользователя; только оно снимает
    /// состояние «отключено оператором».
    pub fn authenticate_proof(
        &self,
        agent_id: &str,
        challenge: &str,
        proof: &str,
        protocol_version: u32,
        manual_request: bool,
    ) -> AuthCheck {
        let now = now_unix();
        let mut g = self.lock();
        let mut next = g.clone();
        Self::cleanup_locked(&mut next, now);
        if let Some(device) = next.file.devices.iter().find(|d| d.agent_id == agent_id) {
            if device.blocked {
                return AuthCheck::Blocked;
            }
            let Ok(stored) = self.secrets.unprotect(&device.secret_blob) else {
                return AuthCheck::InvalidSecret;
            };
            if !auth::verify_proof(&stored, challenge, agent_id, protocol_version, proof) {
                return AuthCheck::InvalidSecret;
            }
            if device.operator_disconnected && !manual_request {
                return AuthCheck::OperatorDisconnected;
            }
            let summary = device.summary();
            if let Some(d) = next.file.devices.iter_mut().find(|d| d.agent_id == agent_id) {
                d.last_connected = now;
                if manual_request {
                    d.operator_disconnected = false;
                }
            }
            let _ = self.commit_locked(&mut g, next);
            return AuthCheck::Trusted(summary);
        }
        if let Some(p) = next.pending.iter().find(|p| p.agent_id == agent_id) {
            return AuthCheck::Pending { request_id: p.request_id.clone(), code: p.code.clone() };
        }
        if next.file.removed_agents.iter().any(|r| r.agent_id == agent_id) {
            return AuthCheck::Removed;
        }
        AuthCheck::Unknown
    }

    pub fn trusted(&self) -> Vec<TrustedSummary> {
        let g = self.lock();
        let mut v: Vec<_> = g.file.devices.iter().map(TrustedDevice::summary).collect();
        v.sort_by_key(|d| d.name.to_lowercase());
        v
    }

    pub fn trusted_count(&self) -> usize {
        self.lock().file.devices.len()
    }

    pub fn pending_count(&self) -> usize {
        self.lock().pending.len()
    }

    /// Миграция: старые приглашения с require_approval=true должны сохранить
    /// ручной режим, пока оператор явно его не выключит.
    pub fn has_legacy_manual_invites(&self) -> bool {
        self.lock().file.invites.iter().any(|i| i.require_approval && !i.revoked)
    }
    pub fn is_trusted(&self, agent_id: &str) -> bool {
        self.lock().file.devices.iter().any(|d| d.agent_id == agent_id && !d.blocked)
    }

    pub fn clear_pending_for(&self, agent_id: &str) {
        let mut g = self.lock();
        let mut next = g.clone();
        next.pending.retain(|p| p.agent_id != agent_id);
        let _ = self.commit_locked(&mut g, next);
    }

    /// Повторная проверка в момент окончательной регистрации сетевой сессии:
    /// закрывает гонку между проверкой HMAC и удалением/отключением.
    pub fn session_state(&self, agent_id: &str) -> SessionState {
        let g = self.lock();
        if let Some(d) = g.file.devices.iter().find(|d| d.agent_id == agent_id) {
            if d.operator_disconnected {
                SessionState::OperatorDisconnected
            } else {
                SessionState::Allowed
            }
        } else if g.file.removed_agents.iter().any(|r| r.agent_id == agent_id) {
            SessionState::Removed
        } else {
            SessionState::Missing
        }
    }

    pub fn session_generation(&self, agent_id: &str) -> Option<u64> {
        self.lock()
            .file
            .devices
            .iter()
            .find(|d| d.agent_id == agent_id)
            .map(|d| d.generation)
    }

    pub fn set_operator_disconnected(&self, agent_id: &str, disconnected: bool) -> Result<(), String> {
        let mut g = self.lock();
        let mut next = g.clone();
        let Some(d) = next.file.devices.iter_mut().find(|d| d.agent_id == agent_id) else {
            return Err("устройство не найдено".into());
        };
        if d.operator_disconnected == disconnected {
            return Ok(());
        }
        d.operator_disconnected = disconnected;
        self.commit_locked(&mut g, next)?;
        jlog!(
            "[FleetTrust] Устройство {} {}",
            if disconnected { "отключено оператором" } else { "разрешено к подключению" },
            agent_id
        );
        Ok(())
    }

    pub fn rename_device(&self, agent_id: &str, name: &str) -> Result<TrustedSummary, String> {
        let name = name.trim();
        if name.is_empty() || name.len() > 128 {
            return Err("некорректное имя устройства".into());
        }
        let mut g = self.lock();
        let mut next = g.clone();
        let Some(d) = next.file.devices.iter_mut().find(|d| d.agent_id == agent_id) else {
            return Err("устройство не найдено".into());
        };
        d.operator_name = Some(name.into());
        d.name = name.into();
        let summary = d.summary();
        self.commit_locked(&mut g, next)?;
        Ok(summary)
    }

    /// Сбросить пользовательское имя Controller к последнему имени Agent.
    pub fn reset_device_name(&self, agent_id: &str) -> Result<TrustedSummary, String> {
        let mut g = self.lock();
        let mut next = g.clone();
        let Some(d) = next.file.devices.iter_mut().find(|d| d.agent_id == agent_id) else {
            return Err("устройство не найдено".into());
        };
        d.operator_name = None;
        d.name = if d.agent_name.trim().is_empty() {
            d.computer.clone()
        } else {
            d.agent_name.clone()
        };
        let summary = d.summary();
        self.commit_locked(&mut g, next)?;
        Ok(summary)
    }

    /// Обновить имя, полученное от Agent при успешном подключении. Явное имя
    /// оператора имеет приоритет и не заменяется.
    pub fn update_agent_name(
        &self,
        agent_id: &str,
        generation: u64,
        agent_name: &str,
    ) -> Result<String, String> {
        let name = agent_name.trim();
        let name = if name.is_empty() { "Агент" } else { name };
        if name.len() > 128 {
            return Err("некорректное имя агента".into());
        }
        let mut g = self.lock();
        let mut next = g.clone();
        let Some(d) = next
            .file
            .devices
            .iter_mut()
            .find(|d| d.agent_id == agent_id && d.generation == generation)
        else {
            return Err("запись доверия изменилась; имя не обновлено".into());
        };
        d.agent_name = name.to_string();
        if d.operator_name.is_none() {
            d.name = name.to_string();
        }
        let display = d.name.clone();
        self.commit_locked(&mut g, next)?;
        Ok(display)
    }

    /// Удаление доверия. Место в лимите освобождается автоматически, потому
    /// что лимит считается по фактическому реестру устройств.
    pub fn delete_device(&self, agent_id: &str) -> Result<(), String> {
        let mut g = self.lock();
        let mut next = g.clone();
        if !next.file.devices.iter().any(|d| d.agent_id == agent_id) {
            return Err("устройство не найдено".into());
        }
        next.file.devices.retain(|d| d.agent_id != agent_id);
        next.pending.retain(|p| p.agent_id != agent_id);
        push_removed(&mut next.file, agent_id, now_unix());
        self.commit_locked(&mut g, next)?;
        jlog!("[FleetTrust] Устройство удалено: {agent_id}");
        Ok(())
    }

    /// Отмена pending-запроса, аутентифицированная индивидуальным секретом
    /// именно этого запроса. Чужой AgentId/request_id отменить нельзя.
    pub fn cancel_pending(
        &self,
        agent_id: &str,
        request_id: &str,
        proof: &str,
        protocol_version: u32,
    ) -> Result<(), String> {
        let mut g = self.lock();
        let mut next = g.clone();
        let Some(pending) = next
            .pending
            .iter()
            .find(|p| p.request_id == request_id && p.agent_id == agent_id)
            .cloned()
        else {
            return Err("ожидающий запрос не найден".into());
        };
        let expected = auth::cancel_proof(&pending.secret, request_id, agent_id, protocol_version);
        if !auth::constant_time_eq(expected.as_bytes(), proof.as_bytes()) {
            return Err("неверное подтверждение отмены".into());
        }
        next.pending.retain(|p| p.request_id != request_id);
        self.commit_locked(&mut g, next)?;
        jlog!("[FleetTrust] Ожидающий запрос отменён: {agent_id}/{request_id}");
        Ok(())
    }

    /// Для тестов: добавить доверенное устройство напрямую, без приглашения.
    #[cfg(any(test, debug_assertions))]
    pub fn add_trusted_for_test(&self, agent_id: &str, secret: &str) -> Result<(), String> {
        let now = now_unix();
        let mut g = self.lock();
        let secret_blob = self.secrets.protect(secret)?;
        g.file.devices.retain(|d| d.agent_id != agent_id);
        let controller_id = g.file.controller_id.clone();
        let generation = g.file.next_generation.saturating_add(1);
        g.file.next_generation = generation;
        g.file.devices.push(TrustedDevice {
            agent_id: agent_id.into(),
            name: agent_id.into(),
            agent_name: agent_id.into(),
            operator_name: None,
            controller_id,
            secret_blob,
            enrollment_id: String::new(),
            operator_disconnected: false,
            generation,
            blocked: false,
            registered_at: now,
            last_connected: now,
            computer: "test".into(),
            app_version: "test".into(),
            os_version: "test".into(),
            arch: std::env::consts::ARCH.into(),
            primary_screen: String::new(),
            capabilities: AgentCapabilities::default(),
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("presentator_trust_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn attempt(id: &str, secret: &str, token: &str) -> EnrollmentAttempt {
        EnrollmentAttempt {
            agent_id: id.into(),
            name: format!("Device {id}"),
            address: "127.0.0.1:1".into(),
            computer: "PC".into(),
            app_version: "test".into(),
            os_version: "test".into(),
            arch: "x86_64".into(),
            primary_screen: "1920x1080".into(),
            capabilities: AgentCapabilities::default(),
            invite_token: token.into(),
            secret: secret.into(),
        }
    }

    #[test]
    fn trust_and_invites_persist_without_plaintext_secret() {
        let dir = temp("persist");
        let path = dir.join("fleet_trust.json");
        let store = SecurityStore::load(
            &path,
            "controller-1",
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        ).unwrap();
        let (inv, token) = store
            .create_invite("Invite", Some(now_unix() + 3600), 2, false, Vec::new(), false)
            .unwrap();
        let secret = "a".repeat(64);
        assert!(matches!(store.enroll(attempt("agent-1", &secret, &token), false, false), Ok(EnrollmentDecision::Accepted { .. })));
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains(&secret), "индивидуальный секрет не хранится открыто");
        assert!(!text.contains(&token), "токен приглашения хранится только как хеш");
        drop(store);
        let again = SecurityStore::load(
            &path,
            "controller-1",
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        ).unwrap();
        assert_eq!(again.trusted_count(), 1);
        assert!(matches!(again.authenticated("agent-1", &secret), AuthCheck::Trusted(_)));
        assert_eq!(again.invites()[0].id, inv.id);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn lost_response_recovery_does_not_consume_limit_twice() {
        let store = SecurityStore::new_in_memory(
            "controller-1",
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        );
        let (inv, token) = store
            .create_invite("Invite", Some(now_unix() + 3600), 1, false, Vec::new(), false)
            .unwrap();
        let secret = "c".repeat(64);
        assert!(matches!(store.enroll(attempt("agent", &secret, &token), false, false), Ok(EnrollmentDecision::Accepted { .. })));
        // Ответ потерян, Agent повторяет EnrollmentRequest уже после регистрации.
        assert!(matches!(
            store.enroll(attempt("agent", &secret, &token), false, false),
            Ok(EnrollmentDecision::Accepted { already_trusted: true })
        ));
        assert_eq!(store.invites()[0].used, 1);
        assert_eq!(store.invites()[0].id, inv.id);
        assert_eq!(store.trusted_count(), 1);
    }

    #[test]
    fn wrong_secret_cannot_capture_registered_agent() {
        let store = SecurityStore::new_in_memory(
            "controller-1",
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        );
        let (_, token) = store
            .create_invite("Invite", Some(now_unix() + 3600), 2, false, Vec::new(), false)
            .unwrap();
        let good = "d".repeat(64);
        let bad = "e".repeat(64);
        assert!(store.enroll(attempt("agent", &good, &token), false, false).is_ok());
        assert!(matches!(
            store.enroll(attempt("agent", &bad, &token), false, false),
            Err(EnrollmentFailure::AlreadyRegistered)
        ));
        assert!(matches!(store.authenticated("agent", &bad), AuthCheck::InvalidSecret));
    }

    #[test]
    fn disconnect_delete_and_reregistration_are_persisted_and_enforced() {
        let dir = temp("delete");
        let path = dir.join("fleet_trust.json");
        let store = SecurityStore::load(
            &path,
            "controller-1",
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        ).unwrap();
        let (inv, token) = store
            .create_invite("Invite", Some(now_unix() + 3600), 1, false, Vec::new(), false)
            .unwrap();
        let secret = "f".repeat(64);
        assert!(store.enroll(attempt("agent", &secret, &token), false, false).is_ok());
        assert_eq!(store.invites()[0].used, 1);

        store.set_operator_disconnected("agent", true).unwrap();
        assert!(matches!(store.authenticated("agent", &secret), AuthCheck::OperatorDisconnected));
        // Явный Connect снимает состояние и сохраняет прежний секрет.
        assert!(matches!(
            store.authenticate_proof("agent", "c", &crate::auth::proof(&secret, "c", "agent", crate::protocol::FLEET_PROTOCOL_VERSION), crate::protocol::FLEET_PROTOCOL_VERSION, true),
            AuthCheck::Trusted(_)
        ));
        assert!(matches!(store.authenticated("agent", &secret), AuthCheck::Trusted(_)));

        // Удаление освобождает место в лимите и делает старый секрет недействительным.
        store.delete_device("agent").unwrap();
        assert_eq!(store.invites()[0].used, 0);
        assert!(matches!(store.authenticated("agent", &secret), AuthCheck::Removed));
        assert!(matches!(store.enroll(attempt("agent", &secret, &token), false, false), Err(EnrollmentFailure::DeviceRemoved)));

        // Старая автоматическая попытка отклонена; явный Connect с новым секретом
        // создаёт новую запись и снова занимает место.
        let new_secret = "9".repeat(64);
        assert!(matches!(
            store.enroll(attempt("agent", &new_secret, &token), false, true),
            Ok(EnrollmentDecision::Accepted { .. })
        ));
        assert_eq!(store.invites()[0].used, 1);
        assert!(matches!(store.authenticated("agent", &new_secret), AuthCheck::Trusted(_)));
        assert!(matches!(store.authenticated("agent", &secret), AuthCheck::InvalidSecret));

        let again = SecurityStore::load(
            &path,
            "controller-1",
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        ).unwrap();
        assert!(matches!(again.authenticated("agent", &new_secret), AuthCheck::Trusted(_)));
        assert_eq!(again.invites()[0].used, 1);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(inv.max_registrations, 1);
    }

    #[test]
    fn rejected_pending_request_requires_explicit_connect() {
        let store = SecurityStore::new_in_memory(
            "controller-1",
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        );
        let (_, token) = store
            .create_invite("Invite", Some(now_unix() + 3600), 1, true, Vec::new(), false)
            .unwrap();
        let secret = "1".repeat(64);
        assert!(matches!(store.enroll(attempt("agent", &secret, &token), true, true), Ok(EnrollmentDecision::Pending(_))));
        let pending = store.pending();
        store.reject(&pending[0].request_id).unwrap();
        assert!(matches!(store.authenticated("agent", &secret), AuthCheck::Removed));
        assert!(matches!(store.enroll(attempt("agent", &secret, &token), true, false), Err(EnrollmentFailure::DeviceRemoved)));
        assert!(matches!(
            store.enroll(attempt("agent", &secret, &token), true, true),
            Ok(EnrollmentDecision::Pending(_))
        ));
    }

    #[test]
    fn limit_counts_current_devices_not_history_and_frees_on_delete() {
        let store = SecurityStore::new_in_memory(
            "controller-1",
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        );
        let (invite, token) = store
            .create_invite("Invite", None, 2, false, Vec::new(), false)
            .unwrap();
        assert!(invite.expires_at.is_none());
        assert!(store.enroll(attempt("a", &"a".repeat(64), &token), false, false).is_ok());
        assert!(store.enroll(attempt("b", &"b".repeat(64), &token), false, false).is_ok());
        assert!(matches!(
            store.enroll(attempt("c", &"c".repeat(64), &token), false, false),
            Err(EnrollmentFailure::Limit)
        ));
        // Повторное подключение уже зарегистрированного AgentId не тратит место.
        for _ in 0..100 {
            assert!(store.enroll(attempt("a", &"a".repeat(64), &token), false, false).is_ok());
        }
        assert_eq!(store.invites()[0].used, 2);
        store.delete_device("a").unwrap();
        assert_eq!(store.invites()[0].used, 1);
        assert!(store.enroll(attempt("c", &"c".repeat(64), &token), false, false).is_ok());
        assert_eq!(store.invites()[0].used, 2);
    }

    #[test]
    fn save_failure_does_not_publish_in_memory_changes() {
        let dir = temp("savefail");
        let path = dir.join("fleet_trust.json");
        let store = SecurityStore::load(
            &path,
            "controller-1",
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        ).unwrap();
        store.inject_save_failure();
        assert!(store.create_invite("Invite", None, 1, false, Vec::new(), false).is_err());
        assert!(store.invites().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn filled_indefinite_invite_is_not_evicted_and_reuses_freed_seat() {
        let store = SecurityStore::new_in_memory(
            "controller-1",
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        );
        let (filled, token) = store
            .create_invite("Filled", None, 1, false, Vec::new(), false)
            .unwrap();
        let secret = "e".repeat(64);
        assert!(store.enroll(attempt("seat", &secret, &token), false, false).is_ok());
        assert_eq!(store.invite_state(&store.invites()[0]), InviteState::Full);
        // Заполняем реестр другими действующими приглашениями.
        for i in 0..(MAX_INVITES - 1) {
            store
                .create_invite(&format!("I{i}"), None, 100, false, Vec::new(), false)
                .unwrap();
        }
        let err = store.create_invite("Overflow", None, 1, false, Vec::new(), false).unwrap_err();
        assert!(err.contains("предел количества приглашений"), "{err}");
        assert!(store.invites().iter().any(|i| i.id == filled.id), "заполненное приглашение сохранено");
        // Удаление освобождает место; исходный файл снова работает.
        store.delete_device("seat").unwrap();
        assert_eq!(store.invites().iter().find(|i| i.id == filled.id).unwrap().used, 0);
        assert!(store.enroll(attempt("seat2", &"d".repeat(64), &token), false, false).is_ok());
        assert_eq!(store.invites().iter().find(|i| i.id == filled.id).unwrap().used, 1);
    }

    #[test]
    fn filled_invite_survives_restart_and_frees_after_delete() {
        let dir = temp("filledreload");
        let path = dir.join("fleet_trust.json");
        let store = SecurityStore::load(
            &path,
            "controller-1",
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        ).unwrap();
        let (invite, token) = store
            .create_invite("Filled", None, 1, false, Vec::new(), false)
            .unwrap();
        assert!(store.enroll(attempt("one", &"1".repeat(64), &token), false, false).is_ok());
        drop(store);
        let again = SecurityStore::load(
            &path,
            "controller-1",
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        ).unwrap();
        let summary = again.invites().into_iter().find(|i| i.id == invite.id).unwrap();
        assert_eq!(again.invite_state(&summary), InviteState::Full);
        again.delete_device("one").unwrap();
        assert!(again.enroll(attempt("two", &"2".repeat(64), &token), false, false).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pending_expiry_is_terminal_until_explicit_connect() {
        let store = SecurityStore::new_in_memory(
            "controller-1",
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        );
        let (_, token) = store
            .create_invite("Invite", None, 1, true, Vec::new(), false)
            .unwrap();
        let secret = "f".repeat(64);
        assert!(matches!(
            store.enroll(attempt("wait", &secret, &token), true, true),
            Ok(EnrollmentDecision::Pending(_))
        ));
        {
            let mut g = store.lock();
            for p in &mut g.pending {
                p.expires_at = now_unix().saturating_sub(1);
            }
        }
        assert!(store.pending().is_empty());
        assert_eq!(store.pending_count(), 0);
        assert!(matches!(
            store.enroll(attempt("wait", &secret, &token), true, false),
            Err(EnrollmentFailure::AttemptExpired)
        ));
        // Явный Connect создаёт новую попытку.
        assert!(matches!(
            store.enroll(attempt("wait", &secret, &token), true, true),
            Ok(EnrollmentDecision::Pending(_))
        ));
    }

    #[test]
    fn trust_generation_changes_on_delete_and_reregistration() {
        let store = SecurityStore::new_in_memory(
            "controller-1",
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        );
        let (_, token) = store
            .create_invite("Invite", None, 1, false, Vec::new(), false)
            .unwrap();
        let old = "1".repeat(64);
        assert!(store.enroll(attempt("gen", &old, &token), false, false).is_ok());
        let old_proof = crate::auth::proof(&old, "c", "gen", crate::protocol::FLEET_PROTOCOL_VERSION);
        let old_check = store.authenticate_proof(
            "gen",
            "c",
            &old_proof,
            crate::protocol::FLEET_PROTOCOL_VERSION,
            false,
        );
        let old_gen = match old_check {
            AuthCheck::Trusted(summary) => summary.generation,
            other => panic!("ожидалось Trusted: {other:?}"),
        };
        store.delete_device("gen").unwrap();
        let new = "2".repeat(64);
        assert!(store.enroll(attempt("gen", &new, &token), false, true).is_ok());
        let new_gen = store.session_generation("gen").unwrap();
        assert!(new_gen > old_gen, "поколение должно увеличиться");
        assert_ne!(old_gen, new_gen, "старая авторизация не подходит новой записи");
        assert!(matches!(
            store.authenticate_proof(
                "gen",
                "c",
                &old_proof,
                crate::protocol::FLEET_PROTOCOL_VERSION,
                false
            ),
            AuthCheck::InvalidSecret
        ));
        assert_eq!(store.session_generation("gen"), Some(new_gen));
    }

    #[test]
    fn create_empty_trust_file_is_loadable_and_errors_are_not_hidden() {
        let dir = temp("emptytrust");
        let path = dir.join("fleet_trust.json");
        SecurityStore::create_empty(&path, "controller-1", &presentator_platform_windows::WindowsFileLockProvider).unwrap();
        let store = SecurityStore::load(
            &path,
            "controller-1",
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        ).unwrap();
        assert_eq!(store.trusted_count(), 0);
        let blocker = dir.join("blocked");
        std::fs::write(&blocker, b"not a directory").unwrap();
        assert!(SecurityStore::create_empty(&blocker.join("trust.json"), "controller-1", &presentator_platform_windows::WindowsFileLockProvider).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn agent_name_updates_unless_operator_renamed_then_reset_restores() {
        let dir = temp("names");
        let path = dir.join("fleet_trust.json");
        let store = SecurityStore::load(
            &path,
            "controller-1",
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        ).unwrap();
        let (_, token) = store
            .create_invite("Invite", None, 1, false, Vec::new(), false)
            .unwrap();
        assert!(store.enroll(attempt("named", &"5".repeat(64), &token), false, false).is_ok());
        let generation = store.session_generation("named").unwrap();
        assert_eq!(store.update_agent_name("named", generation, "Agent A").unwrap(), "Agent A");

        // Оператор задал своё имя — оно имеет приоритет.
        store.rename_device("named", "Operator Name").unwrap();
        assert_eq!(
            store.update_agent_name("named", generation, "Agent B").unwrap(),
            "Operator Name"
        );
        let summary = store.trusted().into_iter().find(|d| d.agent_id == "named").unwrap();
        assert_eq!(summary.agent_name, "Agent B");
        assert_eq!(summary.operator_name.as_deref(), Some("Operator Name"));
        assert_eq!(summary.name, "Operator Name");

        // Сброс возвращает актуальное имя Agent, а не первоначальное A.
        let reset = store.reset_device_name("named").unwrap();
        assert_eq!(reset.name, "Agent B");
        assert!(reset.operator_name.is_none());

        // Имя и отсутствие пользовательского переименования сохраняются.
        drop(store);
        let again = SecurityStore::load(
            &path,
            "controller-1",
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        ).unwrap();
        let summary = again.trusted().into_iter().find(|d| d.agent_id == "named").unwrap();
        assert_eq!(summary.name, "Agent B");
        assert_eq!(summary.agent_name, "Agent B");
        assert!(summary.operator_name.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn revoke_invite_removes_registry_entry_and_cancels_pending() {
        let store = SecurityStore::new_in_memory(
            "controller-1",
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        );
        let (invite, token) = store
            .create_invite("Invite", None, 2, true, Vec::new(), false)
            .unwrap();
        assert!(matches!(
            store.enroll(attempt("waiting", &"6".repeat(64), &token), true, true),
            Ok(EnrollmentDecision::Pending(_))
        ));
        assert_eq!(store.pending_count(), 1);
        store.revoke_invite(&invite.id).unwrap();
        assert!(store.invites().is_empty());
        assert_eq!(store.pending_count(), 0);
        assert!(matches!(
            store.enroll(attempt("new", &"7".repeat(64), &token), false, true),
            Err(EnrollmentFailure::InvalidToken)
        ));
    }

    #[test]
    fn revoke_all_clears_invites_but_keeps_trusted_agents() {
        let store = SecurityStore::new_in_memory(
            "controller-1",
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        );
        let (_, token) = store
            .create_invite("One", None, 1, false, Vec::new(), false)
            .unwrap();
        let (_, token2) = store
            .create_invite("Two", None, 1, false, Vec::new(), false)
            .unwrap();
        let secret = "8".repeat(64);
        assert!(store.enroll(attempt("kept", &secret, &token), false, false).is_ok());
        store.revoke_all_invites().unwrap();
        assert!(store.invites().is_empty());
        assert!(matches!(
            store.enroll(attempt("other", &"9".repeat(64), &token2), false, true),
            Err(EnrollmentFailure::InvalidToken)
        ));
        assert!(matches!(store.authenticated("kept", &secret), AuthCheck::Trusted(_)));
    }

    #[test]
    fn revoke_failure_does_not_report_false_success() {
        let dir = temp("revokefail");
        let path = dir.join("fleet_trust.json");
        let store = SecurityStore::load(
            &path,
            "controller-1",
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        ).unwrap();
        let (invite, _) = store
            .create_invite("Invite", None, 1, false, Vec::new(), false)
            .unwrap();
        store.inject_save_failure();
        assert!(store.revoke_invite(&invite.id).is_err());
        assert!(store.invite_exists(&invite.id), "память не опубликовала удаление");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn revoked_invites_are_removed_during_load_migration() {
        let dir = temp("revokedmigration");
        let path = dir.join("fleet_trust.json");
        let store = SecurityStore::load(
            &path,
            "controller-1",
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        ).unwrap();
        let (revoked, _) = store
            .create_invite("Revoked", None, 10, false, Vec::new(), false)
            .unwrap();
        let (active, _) = store
            .create_invite("Active", None, 10, false, Vec::new(), false)
            .unwrap();
        drop(store);
        // Имитируем реестр прежней версии, где аннулирование оставляло запись.
        let mut file: TrustFile = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        for i in &mut file.invites {
            if i.id == revoked.id {
                i.revoked = true;
            }
        }
        std::fs::write(&path, serde_json::to_string_pretty(&file).unwrap()).unwrap();
        let loaded = SecurityStore::load(
            &path,
            "controller-1",
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        ).unwrap();
        assert!(loaded.invite_exists(&active.id));
        assert!(!loaded.invite_exists(&revoked.id));
        let disk: TrustFile = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert!(disk.invites.iter().all(|i| !i.revoked), "миграция записана на диск");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn lab_invites_do_not_accumulate_for_same_agent() {
        let store = SecurityStore::new_in_memory(
            "controller-1",
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        );
        let (_, _) = store
            .create_invite("Lab A", None, 1, false, vec!["lab-a".into()], true)
            .unwrap();
        let (other, _) = store
            .create_invite("Lab B", None, 1, false, vec!["lab-b".into()], true)
            .unwrap();
        store.delete_lab_invites_for_agent("lab-a").unwrap();
        assert_eq!(store.invites().len(), 1);
        assert_eq!(store.invites()[0].id, other.id);
        let (_, _) = store
            .create_invite("Lab A2", None, 1, false, vec!["lab-a".into()], true)
            .unwrap();
        store.delete_lab_invites_for_agent("lab-a").unwrap();
        assert_eq!(store.invites().len(), 1, "одно служебное приглашение на агента");
        let (work, _) = store
            .create_invite("Work", None, 1, false, Vec::new(), false)
            .unwrap();
        store.delete_all_lab_invites().unwrap();
        let left = store.invites();
        assert_eq!(left.len(), 1, "рабочее приглашение сохранено");
        assert_eq!(left[0].id, work.id);
    }

    #[test]
    fn manual_approval_without_edit_leaves_name_agent_owned() {
        let store = SecurityStore::new_in_memory(
            "controller-1",
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        );
        let (_, token) = store
            .create_invite("Manual", None, 1, true, Vec::new(), false)
            .unwrap();
        let request = match store
            .enroll(attempt("manual-a", &"a".repeat(64), &token), true, true)
            .unwrap()
        {
            EnrollmentDecision::Pending(p) => p,
            _ => panic!("ожидался pending"),
        };
        let approved = store.approve(&request.request_id, None).unwrap();
        assert!(approved.operator_name.is_none(), "предзаполненное имя не стало пользовательским");
        assert_eq!(approved.agent_name, "Device manual-a");
        let generation = approved.generation;
        assert_eq!(store.update_agent_name("manual-a", generation, "Name B").unwrap(), "Name B");
        let again = store.trusted().into_iter().find(|d| d.agent_id == "manual-a").unwrap();
        assert_eq!(again.name, "Name B");
        assert!(again.operator_name.is_none());
    }

    #[test]
    fn bulk_approval_without_edit_keeps_agent_names_authoritative() {
        let store = SecurityStore::new_in_memory(
            "controller-1",
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        );
        let (_, token) = store
            .create_invite("Bulk", None, 2, true, Vec::new(), false)
            .unwrap();
        for (i, id) in ["bulk-a", "bulk-b"].iter().enumerate() {
            assert!(matches!(
                store.enroll(attempt(id, &format!("{:064x}", i + 1), &token), true, true),
                Ok(EnrollmentDecision::Pending(_))
            ));
        }
        let ids: Vec<String> = store.pending().iter().map(|p| p.request_id.clone()).collect();
        let empty = std::collections::HashMap::new();
        let (approved, failed) = store.approve_all(&ids, &empty).unwrap();
        assert_eq!((approved, failed.len()), (2, 0));
        let devices = store.trusted();
        assert!(devices.iter().all(|d| d.operator_name.is_none()));
        let generation = devices.iter().find(|d| d.agent_id == "bulk-a").unwrap().generation;
        assert_eq!(store.update_agent_name("bulk-a", generation, "Renamed A").unwrap(), "Renamed A");
        let again = store.trusted().into_iter().find(|d| d.agent_id == "bulk-a").unwrap();
        assert_eq!(again.name, "Renamed A");
        assert!(again.operator_name.is_none());
    }

    #[test]
    fn explicit_operator_name_still_wins_after_manual_approval() {
        let store = SecurityStore::new_in_memory(
            "controller-1",
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        );
        let (_, token) = store
            .create_invite("Manual", None, 1, true, Vec::new(), false)
            .unwrap();
        let request = match store
            .enroll(attempt("manual-c", &"c".repeat(64), &token), true, true)
            .unwrap()
        {
            EnrollmentDecision::Pending(p) => p,
            _ => panic!("ожидался pending"),
        };
        let approved = store
            .approve(&request.request_id, Some("Operator Name".into()))
            .unwrap();
        assert_eq!(approved.operator_name.as_deref(), Some("Operator Name"));
        assert_eq!(
            store.update_agent_name("manual-c", approved.generation, "Agent New Name").unwrap(),
            "Operator Name"
        );
    }

    #[test]
    fn auth_then_delete_cannot_register_new_session() {
        let store = SecurityStore::new_in_memory(
            "controller-1",
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        );
        let (_, token) = store
            .create_invite("Invite", None, 1, false, Vec::new(), false)
            .unwrap();
        let secret = "6".repeat(64);
        assert!(store.enroll(attempt("race", &secret, &token), false, false).is_ok());
        let proof = crate::auth::proof(&secret, "challenge", "race", crate::protocol::FLEET_PROTOCOL_VERSION);
        assert!(matches!(
            store.authenticate_proof("race", "challenge", &proof, crate::protocol::FLEET_PROTOCOL_VERSION, false),
            AuthCheck::Trusted(_)
        ));
        // Между проверкой секрета и регистрацией сессии устройство удалено.
        store.delete_device("race").unwrap();
        assert_eq!(store.session_state("race"), SessionState::Removed);
        assert!(matches!(
            store.authenticate_proof("race", "challenge", &proof, crate::protocol::FLEET_PROTOCOL_VERSION, false),
            AuthCheck::Removed
        ));
    }

    #[test]
    fn pending_cancel_requires_proof_and_frees_reservation() {
        let store = SecurityStore::new_in_memory(
            "controller-1",
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        );
        let (invite, token) = store
            .create_invite("Invite", None, 1, true, Vec::new(), false)
            .unwrap();
        let secret = "8".repeat(64);
        assert!(matches!(
            store.enroll(attempt("cancel-me", &secret, &token), true, true),
            Ok(EnrollmentDecision::Pending(_))
        ));
        let pending = store.pending();
        let request_id = pending[0].request_id.clone();
        let bad = crate::auth::cancel_proof(&"0".repeat(64), &request_id, "cancel-me", crate::protocol::FLEET_PROTOCOL_VERSION);
        assert!(store.cancel_pending("cancel-me", &request_id, &bad, crate::protocol::FLEET_PROTOCOL_VERSION).is_err());
        assert_eq!(store.pending_count(), 1);
        let proof = crate::auth::cancel_proof(&secret, &request_id, "cancel-me", crate::protocol::FLEET_PROTOCOL_VERSION);
        store.cancel_pending("cancel-me", &request_id, &proof, crate::protocol::FLEET_PROTOCOL_VERSION).unwrap();
        assert_eq!(store.pending_count(), 0);
        assert_eq!(store.invites()[0].used, 0);
        // Место снова доступно.
        assert!(matches!(
            store.enroll(attempt("next", &"7".repeat(64), &token), true, true),
            Ok(EnrollmentDecision::Pending(_))
        ));
        assert_eq!(invite.max_registrations, 1);
    }

    #[test]
    fn approve_all_snapshots_requests_and_reports_partial_result() {
        let store = SecurityStore::new_in_memory(
            "controller-1",
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        );
        let (invite, token) = store
            .create_invite("Invite", None, 3, true, Vec::new(), false)
            .unwrap();
        for i in 0..3 {
            assert!(matches!(
                store.enroll(attempt(&format!("a{i}"), &format!("{:064x}", i + 1), &token), true, true),
                Ok(EnrollmentDecision::Pending(_))
            ));
        }
        let names = std::collections::HashMap::new();
        let ids: Vec<String> = store.pending().iter().map(|p| p.request_id.clone()).collect();
        let (approved, failed) = store.approve_all(&ids, &names).unwrap();
        assert_eq!((approved, failed.len()), (3, 0));
        assert_eq!(store.pending_count(), 0);
        assert_eq!(store.trusted_count(), 3);
        assert_eq!(store.invites()[0].used, 3);
        assert_eq!(invite.max_registrations, 3);

        // Просроченное приглашение: массовая операция не подтверждает запросы.
        let now = now_unix();
        let (_, token2) = store
            .create_invite("Expiring", Some(now + 1), 2, true, Vec::new(), false)
            .unwrap();
        for i in 0..2 {
            assert!(matches!(
                store.enroll(attempt(&format!("b{i}"), &format!("{:064x}", i + 10), &token2), true, true),
                Ok(EnrollmentDecision::Pending(_))
            ));
        }
        std::thread::sleep(Duration::from_millis(1100));
        let ids: Vec<String> = store.pending().iter().map(|p| p.request_id.clone()).collect();
        let (approved, failed) = store.approve_all(&ids, &names).unwrap();
        assert_eq!(approved, 0);
        assert_eq!(failed.len(), 2);
        assert_eq!(store.pending_count(), 2);
    }

    #[test]
    fn approve_all_uses_fixed_request_ids_and_leaves_new_request_pending() {
        let store = SecurityStore::new_in_memory(
            "controller-1",
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        );
        let (_, token) = store
            .create_invite("Invite", None, 10, true, Vec::new(), false)
            .unwrap();
        for id in ["a", "b"] {
            assert!(matches!(
                store.enroll(attempt(id, &format!("{:064x}", id.len()), &token), true, true),
                Ok(EnrollmentDecision::Pending(_))
            ));
        }
        let fixed: Vec<String> = store.pending().iter().map(|p| p.request_id.clone()).collect();
        // Запрос C появляется после «нажатия» и не должен попасть в операцию.
        assert!(matches!(
            store.enroll(attempt("c", &"c".repeat(64), &token), true, true),
            Ok(EnrollmentDecision::Pending(_))
        ));
        let names = std::collections::HashMap::new();
        let (approved, failed) = store.approve_all(&fixed, &names).unwrap();
        assert_eq!((approved, failed.len()), (2, 0));
        let pending = store.pending();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].agent_id, "c");
    }

    #[test]
    fn trust_v1_migrates_blocked_and_does_not_expand_old_invite_limit() {
        let dir = temp("migrate");
        let path = dir.join("fleet_trust.json");
        let secret_blob = presentator_platform_windows::protect(&"a".repeat(64)).unwrap();
        let mut file = TrustFile::new("controller-1");
        file.format_version = 1;
        file.invites.push(Invite {
            id: "old-invite".into(),
            name: "Old".into(),
            token_hash: "0".repeat(64),
            issued_at: now_unix().saturating_sub(100),
            expires_at: Some(now_unix() + 3600),
            max_registrations: 10,
            used: 2,
            require_approval: true,
            revoked: false,
            expected_agents: Vec::new(),
            lab: false,
        });
        file.devices.push(TrustedDevice {
            agent_id: "legacy-ok".into(),
            name: "Legacy".into(),
            agent_name: "Legacy".into(),
            operator_name: None,
            controller_id: "controller-1".into(),
            secret_blob: secret_blob.clone(),
            enrollment_id: String::new(),
            operator_disconnected: false,
            generation: 1,
            blocked: false,
            registered_at: now_unix(),
            last_connected: now_unix(),
            computer: "PC".into(),
            app_version: "3.1.0".into(),
            os_version: "Windows".into(),
            arch: "x86_64".into(),
            primary_screen: String::new(),
            capabilities: AgentCapabilities::default(),
        });
        file.devices.push(TrustedDevice {
            agent_id: "legacy-blocked".into(),
            name: "Blocked".into(),
            agent_name: "Blocked".into(),
            operator_name: None,
            controller_id: "controller-1".into(),
            secret_blob: secret_blob.clone(),
            enrollment_id: String::new(),
            operator_disconnected: false,
            generation: 2,
            blocked: true,
            registered_at: now_unix(),
            last_connected: now_unix(),
            computer: "PC".into(),
            app_version: "3.1.0".into(),
            os_version: "Windows".into(),
            arch: "x86_64".into(),
            primary_screen: String::new(),
            capabilities: AgentCapabilities::default(),
        });
        std::fs::write(&path, serde_json::to_string_pretty(&file).unwrap()).unwrap();
        let store = SecurityStore::load(
            &path,
            "controller-1",
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        ).unwrap();
        assert_eq!(store.trusted_count(), 1, "разблокированное legacy-устройство сохранено");
        assert!(matches!(store.authenticated("legacy-ok", &"a".repeat(64)), AuthCheck::Trusted(_)));
        assert!(matches!(store.authenticated("legacy-blocked", &"a".repeat(64)), AuthCheck::Removed));
        let invite = &store.invites()[0];
        assert_eq!(invite.max_registrations, 8, "старый лимит не расширен");
        assert_eq!(invite.used, 0, "привязка старых устройств не угадывается");
        assert!(invite.require_approval, "историческая политика сохранена для миграции");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_trust_file_is_an_error_not_a_silent_reset() {
        let dir = temp("corrupt");
        let path = dir.join("fleet_trust.json");
        std::fs::write(&path, "{broken").unwrap();
        assert!(SecurityStore::load(
            &path,
            "controller-1",
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        ).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{broken");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
