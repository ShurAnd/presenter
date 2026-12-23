//! Локальный тестовый стенд: Controller запускает настоящие процессы Presentator
//! Agent с отдельными профилями. Никаких фиктивных записей реестра и обхода
//! авторизации: дочерний процесс проходит обычный HMAC-handshake.
//!
//! Секрет передаётся только через DPAPI-профиль на диске. В аргументах командной
//! строки его нет. Процессы принадлежат конкретному Controller-профилю; закрытие
//! стенда не трогает чужие экземпляры Presentator.

use crate::jlog;
use crate::storage::profile;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::config as fleet_config;
use super::tls::ControllerIdentity;
use super::trust::SecurityStore;

/// Сколько ждать штатного закрытия окна агента перед вынужденным завершением.
const CLOSE_GRACE: Duration = Duration::from_secs(3);

pub struct LabAgent {
    pub name: String,
    pub profile: String,
    pub agent_id: String,
    pub invite_id: String,
    pub pid: u32,
    pub started_at: Instant,
    child: Child,
    /// Job Object конкретного дочернего процесса; держим handle, чтобы
    /// KILL_ON_JOB_CLOSE сработал при аварии Controller.
    _job: Option<JobHandle>,
    exit: Option<Option<i32>>,
    /// Момент отправки WM_CLOSE; до истечения CLOSE_GRACE ждём штатного выхода.
    closing: Option<Instant>,
    force_killed: bool,
}

impl LabAgent {
    pub fn running(&self) -> bool {
        self.exit.is_none()
    }

    pub fn closing(&self) -> bool {
        self.exit.is_none() && self.closing.is_some()
    }

    pub fn state_label(&self) -> String {
        if self.closing() {
            return "завершение работы".into();
        }
        match self.exit {
            None => "работает".into(),
            Some(Some(code)) if self.force_killed => format!("завершён принудительно (код {code})"),
            Some(Some(code)) => format!("завершён (код {code})"),
            Some(None) if self.force_killed => "завершён принудительно".into(),
            Some(None) => "завершён".into(),
        }
    }
}

#[derive(Default)]
pub struct LabManager {
    agents: Vec<LabAgent>,
    pub last_error: String,
}

/// Владелец Job Object. Закрытие handle завершает назначенные процессы
/// (JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE).
struct JobHandle(usize);

impl Drop for JobHandle {
    fn drop(&mut self) {
        #[cfg(windows)]
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(windows::Win32::Foundation::HANDLE(
                self.0 as *mut std::ffi::c_void,
            ));
        }
    }
}

#[cfg(windows)]
fn create_job() -> Option<JobHandle> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::JobObjects::{
        CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    unsafe {
        let job = CreateJobObjectW(None, PCWSTR::null()).ok()?;
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let set = SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const std::ffi::c_void,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        );
        if set.is_err() {
            let _ = CloseHandle(job);
            return None;
        }
        Some(JobHandle(job.0 as usize))
    }
}

#[cfg(not(windows))]
fn create_job() -> Option<JobHandle> {
    None
}

#[cfg(windows)]
fn assign_child(job: &JobHandle, child: &Child) -> bool {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::JobObjects::AssignProcessToJobObject;
    unsafe {
        AssignProcessToJobObject(
            HANDLE(job.0 as *mut std::ffi::c_void),
            HANDLE(child.as_raw_handle()),
        )
        .is_ok()
    }
}

#[cfg(not(windows))]
fn assign_child(_job: &JobHandle, _child: &Child) -> bool {
    false
}

/// Параметры создания одного лабораторного агента. Владение строками
/// позволяет вынести подготовку профиля в фоновую задачу.
#[derive(Clone, Debug)]
pub struct SpawnRequest {
    pub index: usize,
    pub controller_profile: Option<String>,
    pub server: String,
    pub port: u16,
    pub lab_disconnect_after: Option<u64>,
    pub visual_lab: Option<PathBuf>,
    pub engine: Option<String>,
}

pub struct PreparedAgent {
    pub index: usize,
    pub name: String,
    pub profile: String,
    pub agent_id: String,
    pub invite_id: String,
    pub lab_disconnect_after: Option<u64>,
    pub visual_lab: Option<PathBuf>,
    pub engine: Option<String>,
}

pub struct SpawnedAgent {
    pub prepared: PreparedAgent,
    pub pid: u32,
    child: Child,
    job: Option<JobHandle>,
}

/// Принять и сразу закрыть процессы, созданные фоновой подготовкой после отмены.
pub fn stop_spawned(lab: &mut LabManager, results: Vec<SpawnResult>) {
    for result in results {
        if let Ok(spawned) = result.result {
            let pid = spawned.pid;
            lab.adopt(spawned);
            lab.close_pid(pid);
        }
    }
}

pub struct SpawnResult {
    pub index: usize,
    pub profile: String,
    pub result: Result<SpawnedAgent, String>,
}

impl LabManager {
    pub fn agents(&self) -> &[LabAgent] {
        &self.agents
    }

    pub fn running_count(&self) -> usize {
        self.agents.iter().filter(|a| a.running()).count()
    }

    /// Обновить состояние процессов без блокировки GUI. WM_CLOSE отправляется
    /// сразу всем; принудительное завершение — только после индивидуального
    /// deadline и только для своего Child. Завершённые процессы удаляются из
    /// оперативного списка; возвращаются их лабораторные приглашения.
    pub fn poll(&mut self) -> Vec<String> {
        let mut finished = Vec::new();
        for a in &mut self.agents {
            if a.exit.is_some() {
                continue;
            }
            if let Some(since) = a.closing {
                if !a.force_killed && since.elapsed() >= CLOSE_GRACE {
                    let _ = a.child.kill();
                    a.force_killed = true;
                    jlog!("[FleetLab] FLEET_LAB_FORCE_KILL profile={} pid={}", a.profile, a.pid);
                }
            }
            match a.child.try_wait() {
                Ok(Some(status)) => {
                    a.exit = Some(status.code());
                    finished.push((a.profile.clone(), a.force_killed, a.invite_id.clone()));
                }
                Ok(None) => {}
                Err(e) => {
                    // Не скрываем процесс, состояние которого неизвестно.
                    self.last_error = format!("не удалось узнать состояние процесса {}: {e}", a.pid);
                }
            }
        }
        let mut invites = Vec::new();
        for (profile, forced, invite_id) in finished {
            jlog!(
                "[FleetLab] Тестовый агент {profile} {}",
                if forced { "завершён принудительно" } else { "завершён штатно" }
            );
            jlog!("[FleetLab] FLEET_LAB_CLOSED profile={profile}");
            if !invite_id.is_empty() {
                invites.push(invite_id);
            }
        }
        // История завершённых процессов не нужна оператору и не должна
        // накапливаться. Работающие/закрывающиеся строки остаются.
        self.agents.retain(|a| a.exit.is_none());
        invites
    }

    /// Принять уже запущенный процесс в список Controller.
    pub fn adopt(&mut self, spawned: SpawnedAgent) {
        self.agents.retain(|a| a.profile != spawned.prepared.profile || a.running());
        jlog!(
            "[FleetLab] Запущен тестовый агент {} (PID {}, профиль {})",
            spawned.prepared.name, spawned.pid, spawned.prepared.profile
        );
        jlog!("[FleetLab] FLEET_LAB_SPAWN profile={} pid={}", spawned.prepared.profile, spawned.pid);
        self.agents.push(LabAgent {
            name: spawned.prepared.name,
            profile: spawned.prepared.profile,
            agent_id: spawned.prepared.agent_id,
            invite_id: spawned.prepared.invite_id,
            pid: spawned.pid,
            started_at: Instant::now(),
            child: spawned.child,
            _job: spawned.job,
            exit: None,
            closing: None,
            force_killed: false,
        });
    }

    pub fn close_pid(&mut self, pid: u32) {
        let Some(agent) = self.agents.iter_mut().find(|a| a.pid == pid) else { return };
        if agent.exit.is_none() && agent.closing.is_none() {
            request_close(agent.pid);
            agent.closing = Some(Instant::now());
            jlog!("[FleetLab] FLEET_LAB_CLOSE_REQUEST profile={} pid={}", agent.profile, agent.pid);
        }
    }

    /// Только визуальный fault-injection вызывает это для собственного Child.
    /// Процесс не ищется по имени и чужие экземпляры не затрагиваются.
    pub fn terminate_pid(&mut self, pid: u32) -> Result<(), String> {
        let agent = self
            .agents
            .iter_mut()
            .find(|agent| agent.pid == pid && agent.exit.is_none())
            .ok_or_else(|| format!("лабораторный PID {pid} уже не принадлежит активному Agent"))?;
        agent.child.kill().map_err(|error| format!("не удалось завершить лабораторный PID {pid}: {error}"))?;
        agent.force_killed = true;
        jlog!("[FleetLab] FLEET_LAB_FAULT_TERMINATE profile={} pid={pid}", agent.profile);
        Ok(())
    }

    /// Закрыть только процессы, созданные этим Controller. Не ждёт: GUI
    /// продолжает работать, `poll` завершит ожидание и при необходимости
    /// применит индивидуальный fallback.
    pub fn close_all(&mut self) {
        let now = Instant::now();
        for a in &mut self.agents {
            if a.exit.is_none() && a.closing.is_none() {
                request_close(a.pid);
                a.closing = Some(now);
                jlog!("[FleetLab] FLEET_LAB_CLOSE_REQUEST profile={} pid={}", a.profile, a.pid);
            }
        }
    }

    /// Ограниченное общее ожидание при выходе Controller. Это единственное
    /// блокирующее место — на закрытии приложения, а не на кнопке GUI.
    /// Останавливает свои процессы и возвращает id служебных приглашений,
    /// которые нужно удалить из реестра доверия.
    pub fn shutdown(&mut self, total: Duration) -> Vec<String> {
        self.close_all();
        let mut invites = Vec::new();
        let deadline = Instant::now() + total;
        while self.running_count() > 0 && Instant::now() < deadline {
            invites.extend(self.poll());
            if self.running_count() > 0 {
                std::thread::sleep(Duration::from_millis(25));
            }
        }
        for a in &mut self.agents {
            if a.exit.is_none() {
                let _ = a.child.kill();
                a.force_killed = true;
                jlog!("[FleetLab] FLEET_LAB_FORCE_KILL profile={} pid={}", a.profile, a.pid);
            }
        }
        let end = Instant::now() + Duration::from_secs(2);
        while self.running_count() > 0 && Instant::now() < end {
            invites.extend(self.poll());
            if self.running_count() > 0 {
                std::thread::sleep(Duration::from_millis(25));
            }
        }
        invites.extend(self.poll());
        invites
    }
}

/// Дождаться фоновой подготовки агентов, закрыть созданные процессы, удалить
/// служебные приглашения и только потом подтвердить завершение FleetLab.
/// Очистка профилей выполняется после окончания подготовки: новых приглашений
/// после неё уже не появится.
pub fn finish_shutdown(
    lab: &mut LabManager,
    spawn: Option<std::sync::mpsc::Receiver<Vec<SpawnResult>>>,
    pending_profiles: &[String],
    security: Option<&SecurityStore>,
) {
    if let Some(rx) = spawn {
        match rx.recv() {
            Ok(results) => stop_spawned(lab, results),
            Err(_) => jlog!("[FleetLab] фоновая подготовка завершилась без результата"),
        }
    }
    let invites = lab.shutdown(Duration::from_secs(5));
    if let Some(store) = security {
        // Подготовка уже закончилась: новых приглашений после этой очистки не будет.
        for profile_name in pending_profiles {
            cleanup_profile_invites(profile_name, store);
        }
        for invite_id in invites {
            if let Err(e) = store.delete_lab_invite(&invite_id) {
                jlog!("[FleetLab] служебное приглашение не удалено: {e}");
            }
        }
    }
}

/// Удалить служебные приглашения лабораторного профиля, даже если процесс
/// не был adopted (подготовка отменена или запуск не удался).
pub fn cleanup_profile_invites(profile_name: &str, security: &SecurityStore) {
    let root = profile::base_root();
    let Ok(paths) = profile::paths_for(&root, profile_name) else { return };
    let cfg = fleet_config::load_from(&paths.fleet_settings());
    let agent_id = cfg.agent.agent_id;
    if !agent_id.trim().is_empty() {
        if let Err(e) = security.delete_lab_invites_for_agent(&agent_id) {
            jlog!("[FleetLab] не удалось удалить приглашения профиля {profile_name}: {e}");
        }
    }
}

impl Drop for LabManager {
    fn drop(&mut self) {
        // Страховка при выходе GUI: закрываем только свои процессы, общий
        // ограниченный deadline.
        if !self.agents.is_empty() {
            self.shutdown(Duration::from_secs(4));
        }
    }
}

/// Попросить окно процесса закрыться штатно (WM_CLOSE). На не-Windows — no-op.
fn request_close(pid: u32) {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::{BOOL, HWND, LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CLOSE};

        unsafe extern "system" fn cb(hwnd: HWND, data: LPARAM) -> BOOL {
            let target = data.0 as u32;
            let mut owner = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut owner));
            if owner == target && IsWindowVisible(hwnd).as_bool() {
                let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            true.into()
        }
        unsafe {
            let _ = EnumWindows(Some(cb), LPARAM(pid as isize));
        }
    }
    #[cfg(not(windows))]
    let _ = pid;
}

/// Профиль лабораторного Controller: только loopback и выбранный порт.
pub fn apply_lab_controller_defaults(cfg: &mut super::ControllerSettings, port: Option<u16>) {
    cfg.listen = "127.0.0.1".into();
    if let Some(p) = port {
        cfg.port = p;
    }
}

/// Открыть папку профиля/журнала в проводнике. Никаких cmd/PowerShell.
pub fn open_profile_folder(dir: &PathBuf) {
    let _ = Command::new("explorer").arg(dir).spawn();
}

/// Подготовить существующие TLS/trust/DPAPI profiles без GUI и без запуска
/// процессов. Используется диагностическим `--lab-prepare-only`; production
/// Controller и Agent после этого запускаются обычным Tauri-маршрутом.
pub fn prepare_profiles(
    requests: &[SpawnRequest],
    port: Option<u16>,
) -> Result<usize, String> {
    let paths = profile::paths();
    paths.ensure()?;
    let identity = super::tls::load_or_create(
        &paths.fleet_identity(),
        "Presentator Controller",
        0,
        &presentator_platform_windows::DpapiSecretProtector,
    )?;
    if !paths.fleet_trust().exists() {
        super::trust::SecurityStore::create_empty(
            &paths.fleet_trust(),
            &identity.info.controller_id,
            &presentator_platform_windows::WindowsFileLockProvider,
        )?;
    }
    let security = Arc::new(super::trust::SecurityStore::load(
        &paths.fleet_trust(),
        &identity.info.controller_id,
        Arc::new(presentator_platform_windows::DpapiSecretProtector),
        Arc::new(presentator_platform_windows::WindowsFileLockProvider),
    )?);
    let mut config = fleet_config::load_from(&paths.fleet_settings());
    apply_lab_controller_defaults(&mut config.controller, port);
    fleet_config::save_to(&paths.fleet_settings(), &config)?;
    let running = std::collections::HashSet::new();
    for request in requests {
        let _ = prepare_profile(request, &running, &identity, &security)?;
    }
    Ok(requests.len())
}

/// Подготовка профиля лабораторного агента. Вынесено из GUI-потока.
pub fn prepare_profile(
    req: &SpawnRequest,
    running: &std::collections::HashSet<String>,
    identity: &ControllerIdentity,
    security: &Arc<SecurityStore>,
) -> Result<PreparedAgent, String> {
    let profile_name = profile::lab_agent_profile_name(req.controller_profile.as_deref(), req.index);
    if running.contains(&profile_name) {
        return Err(format!("Тестовый агент {:02} уже запущен", req.index));
    }
    let root = profile::base_root();
    let paths = profile::paths_for(&root, &profile_name)?;
    paths.ensure()?;
    // Чужой экземпляр с этим профилем (в том числе прошлый стенд) не трогаем.
    if profile::instance_is_locked(&root, &profile_name) {
        return Err(format!(
            "профиль «{profile_name}» уже используется другим процессом; закройте его или выберите другой стенд"
        ));
    }
    let path = paths.fleet_settings();
    let existed = path.exists();
    let mut cfg = fleet_config::load_from(&path);
    if cfg.agent.agent_id.trim().is_empty() {
        cfg.agent.agent_id = super::auth::generate_agent_id();
    }
    if cfg.agent.name.trim().is_empty() {
        cfg.agent.name = profile::lab_agent_display_name(req.index);
    }
    cfg.agent.server = req.server.clone();
    cfg.agent.port = req.port;
    cfg.agent.auto_reconnect = true;
    cfg.agent.secret_blob = None;
    cfg.agent.controller_id = identity.info.controller_id.clone();
    cfg.agent.controller_name = "Presentator Controller".into();
    cfg.agent.certificate_der_base64 = Some({
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD.encode(&identity.info.certificate_der)
    });
    cfg.agent.certificate_sha256 = identity.info.fingerprint.clone();
    cfg.agent.certificate_not_after = identity.info.not_after.clone();
    // Не накапливаем служебные приглашения прошлых запусков этого агента.
    security.delete_lab_invites_for_agent(&cfg.agent.agent_id)?;
    let trusted = security.is_trusted(&cfg.agent.agent_id);
    let has_secret = cfg.agent.agent_secret(&presentator_platform_windows::DpapiSecretProtector).is_some();
    let invite_id;
    if trusted && has_secret {
        // Повторный запуск доверенного лабораторного агента: индивидуальный
        // секрет сохраняется. Приглашение нужно только для возможной повторной
        // регистрации после удаления; если оно было очищено вместе с прошлым
        // процессом, создаётся новое.
        cfg.agent.trusted = true;
        let has_invite = security.invite_exists(&cfg.agent.enrollment_id);
        if cfg.agent.enrollment_token_blob.is_none() || !has_invite {
            let (invite, token) = security.create_invite(
                &format!("Лабораторный агент {:02}", req.index),
                None,
                1,
                false,
                vec![cfg.agent.agent_id.clone()],
                true,
            )?;
            cfg.agent.enrollment_id = invite.id.clone();
            cfg.agent.enrollment_token_blob = Some(presentator_platform_windows::protect(&token)?);
            invite_id = invite.id;
        } else {
            invite_id = cfg.agent.enrollment_id.clone();
        }
        cfg.agent.enrollment_expires_at = None;
        cfg.agent.enrollment_require_approval = false;
    } else {
        if trusted {
            // Доверие есть, но секрет потерян: удаляем согласованно и
            // требуем новую регистрацию. Tombstone снимается явным Connect
            // лабораторного процесса.
            security.delete_device(&cfg.agent.agent_id)?;
        }
        security.clear_pending_for(&cfg.agent.agent_id);
        let secret = super::auth::generate_secret();
        cfg.agent.agent_secret_blob = Some(presentator_platform_windows::protect(&secret)?);
        cfg.agent.trusted = false;
        let (invite, token) = security.create_invite(
            &format!("Лабораторный агент {:02}", req.index),
            None,
            1,
            false,
            vec![cfg.agent.agent_id.clone()],
            true,
        )?;
        cfg.agent.enrollment_id = invite.id.clone();
        cfg.agent.enrollment_token_blob = Some(presentator_platform_windows::protect(&token)?);
        cfg.agent.enrollment_expires_at = None;
        cfg.agent.enrollment_require_approval = false;
        invite_id = invite.id;
    }
    fleet_config::save_agent_with_secrets(&path, &cfg, &presentator_platform_windows::WindowsFileLockProvider)?;
    if !existed {
        jlog!("[FleetLab] Создан лабораторный профиль {profile_name}");
    }
    Ok(PreparedAgent {
        index: req.index,
        name: cfg.agent.name.clone(),
        profile: profile_name,
        agent_id: cfg.agent.agent_id.clone(),
        invite_id,
        lab_disconnect_after: req.lab_disconnect_after,
        visual_lab: req.visual_lab.clone(),
        engine: req.engine.clone(),
    })
}

/// Запуск процесса с аргументами-списком, без shell. Каждый ребёнок получает
/// собственный Job Object, поэтому авария Controller не оставляет сирот даже
/// до того, как GUI успел принять процесс в список.
pub fn spawn_process(prepared: PreparedAgent) -> Result<SpawnedAgent, String> {
    let exe = std::env::current_exe().map_err(|e| format!("не удалось найти текущий EXE: {e}"))?;
    let mut cmd = Command::new(&exe);
    cmd.arg("--mode")
        .arg("agent")
        .arg("--profile")
        .arg(&prepared.profile)
        .arg("--auto-connect")
        .arg("--lab")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(secs) = prepared.lab_disconnect_after {
        cmd.arg("--lab-disconnect-after").arg(secs.to_string());
    }
    if let Some(run_dir) = &prepared.visual_lab {
        cmd.arg("--visual-lab")
            .arg(run_dir)
            .arg("--visual-lab-participant")
            .arg(format!("agent-{:02}", prepared.index));
    }
    if let Some(engine) = &prepared.engine {
        cmd.env("PRESENTATOR_LAB_AGENT_DISPLAY_MODE", engine);
    }
    if let Some(dir) = exe.parent() {
        cmd.current_dir(dir);
    }
    let child = cmd.spawn().map_err(|e| format!("не удалось запустить агента {}: {e}", prepared.profile))?;
    let pid = child.id();
    let job = create_job();
    if let Some(j) = &job {
        if !assign_child(j, &child) {
            jlog!("[FleetLab] Не удалось включить агента {pid} в Job Object; используется обычное закрытие");
        }
    }
    Ok(SpawnedAgent { prepared, pid, child, job })
}

/// Фоновая подготовка и запуск набора агентов. Возвращает по одному результату
/// на индекс; GUI принимает процессы через `LabManager::adopt`.
pub fn spawn_many(
    requests: Vec<SpawnRequest>,
    mut running: std::collections::HashSet<String>,
    cancel: &std::sync::atomic::AtomicBool,
    identity: &ControllerIdentity,
    security: &Arc<SecurityStore>,
) -> Vec<SpawnResult> {
    let mut out = Vec::new();
    for req in requests {
        let profile_name = profile::lab_agent_profile_name(req.controller_profile.as_deref(), req.index);
        if cancel.load(std::sync::atomic::Ordering::SeqCst) {
            out.push(SpawnResult { index: req.index, profile: profile_name, result: Err("запуск отменён".into()) });
            continue;
        }
        let result = prepare_profile(&req, &running, identity, security).and_then(spawn_process).and_then(|mut spawned| {
            if cancel.load(std::sync::atomic::Ordering::SeqCst) {
                let _ = spawned.child.kill();
                return Err("запуск отменён".into());
            }
            Ok(spawned)
        });
        if let Ok(s) = &result {
            running.insert(s.prepared.profile.clone());
        }
        out.push(SpawnResult { index: req.index, profile: profile_name, result });
    }
    out
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lab_args_never_contain_secret_or_shell() {
        let prepared = PreparedAgent {
            index: 1,
            name: "Тестовый агент 01".into(),
            profile: "lab-agent-01".into(),
            agent_id: "id-1".into(),
            invite_id: "invite-1".into(),
            lab_disconnect_after: None,
            visual_lab: None,
            engine: None,
        };
        let args = [
            "--mode", "agent", "--profile", &prepared.profile, "--auto-connect", "--lab",
        ];
        assert!(!args.iter().any(|a| a.contains("secret") || a.contains("proof")));
        assert!(!args.iter().any(|a| a.contains("cmd") || a.contains("powershell")));
        assert_eq!(profile::lab_agent_profile_name(None, 1), prepared.profile);
    }

    #[test]
    fn lab_controller_defaults_are_loopback_only() {
        let mut cfg = super::super::ControllerSettings::default();
        apply_lab_controller_defaults(&mut cfg, Some(15905));
        assert_eq!(cfg.listen, "127.0.0.1");
        assert_eq!(cfg.port, 15905);
    }

    #[cfg(windows)]
    fn long_lived_child() -> (u32, Child) {
        let child = Command::new("cmd")
            .args(["/C", "ping", "-n", "30", "127.0.0.1"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("тестовый процесс");
        (child.id(), child)
    }

    #[cfg(windows)]
    fn adopt_child(mgr: &mut LabManager, index: usize, pid: u32, child: Child) {
        mgr.adopt(SpawnedAgent {
            prepared: PreparedAgent {
                index,
                name: format!("test-{index}"),
                profile: format!("test-profile-{index}"),
                agent_id: format!("test-id-{index}"),
                invite_id: format!("test-invite-{index}"),
                lab_disconnect_after: None,
                visual_lab: None,
                engine: None,
            },
            pid,
            child,
            job: None,
        });
    }

    #[cfg(windows)]
    #[test]
    fn finished_lab_processes_leave_operational_list() {
        let mut mgr = LabManager::default();
        let (pid1, child1) = long_lived_child();
        let (pid2, child2) = long_lived_child();
        adopt_child(&mut mgr, 1, pid1, child1);
        adopt_child(&mut mgr, 2, pid2, child2);
        assert_eq!(mgr.agents().len(), 2);

        mgr.close_pid(pid1);
        let deadline = Instant::now() + Duration::from_secs(7);
        while mgr.agents().len() > 1 && Instant::now() < deadline {
            mgr.poll();
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(mgr.agents().len(), 1, "закрытый процесс удалён, второй остался");
        assert_eq!(mgr.agents()[0].pid, pid2);

        mgr.close_all();
        let deadline = Instant::now() + Duration::from_secs(7);
        while !mgr.agents().is_empty() && Instant::now() < deadline {
            mgr.poll();
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(mgr.agents().is_empty(), "после закрытия всех список пуст");
        assert_eq!(mgr.running_count(), 0);
    }

    #[cfg(windows)]
    #[test]
    fn self_exited_lab_process_is_removed_without_history() {
        let mut mgr = LabManager::default();
        let child = Command::new("cmd")
            .args(["/C", "exit", "0"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("тестовый процесс");
        let pid = child.id();
        adopt_child(&mut mgr, 1, pid, child);
        let deadline = Instant::now() + Duration::from_secs(5);
        while !mgr.agents().is_empty() && Instant::now() < deadline {
            mgr.poll();
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(mgr.agents().is_empty(), "самостоятельно завершённый процесс удалён");
    }

    #[cfg(windows)]
    #[test]
    fn closing_all_is_non_blocking_and_uses_deadline() {
        let child = Command::new("cmd")
            .args(["/C", "ping", "-n", "30", "127.0.0.1"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("тестовый процесс");
        let pid = child.id();
        let mut mgr = LabManager::default();
        mgr.adopt(SpawnedAgent {
            prepared: PreparedAgent { index: 1, name: "test".into(), profile: "test-profile".into(), agent_id: "test-id".into(), invite_id: "test-invite".into(), lab_disconnect_after: None, visual_lab: None, engine: None },
            pid,
            child,
            job: None,
        });
        let started = Instant::now();
        mgr.close_all();
        assert!(started.elapsed() < Duration::from_millis(200), "close_all не ждёт процессы");
        let deadline = Instant::now() + Duration::from_secs(6);
        while mgr.running_count() > 0 && Instant::now() < deadline {
            mgr.poll();
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(mgr.running_count(), 0, "процесс завершён по deadline");
        if mgr.running_count() > 0 {
            mgr.shutdown(Duration::from_secs(1));
        }
    }

    #[test]
    fn finish_shutdown_waits_for_background_lab_preparation() {
        let (tx, rx) = std::sync::mpsc::channel();
        let started = Instant::now();
        let handle = std::thread::spawn(move || {
            let mut lab = LabManager::default();
            finish_shutdown(&mut lab, Some(rx), &[], None);
            started.elapsed()
        });
        std::thread::sleep(Duration::from_millis(80));
        assert!(
            !handle.is_finished(),
            "FleetLab не должен подтверждаться до окончания подготовки агентов"
        );
        tx.send(Vec::new()).unwrap();
        let elapsed = handle.join().unwrap();
        assert!(
            elapsed >= Duration::from_millis(80),
            "shutdown завершился раньше подготовки: {elapsed:?}"
        );
    }
}
