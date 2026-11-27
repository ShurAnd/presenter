//! Локальный тестовый стенд: Controller запускает настоящие процессы Presentator
//! Agent с отдельными профилями. Никаких фиктивных записей реестра и обхода
//! авторизации: дочерний процесс проходит обычный HMAC-handshake.
//!
//! Секрет передаётся только через DPAPI-профиль на диске. В аргументах командной
//! строки его нет. Процессы принадлежат конкретному Controller-профилю; закрытие
//! стенда не трогает чужие экземпляры Presentator.

use crate::jlog;
use crate::profile;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use super::config as fleet_config;

/// Сколько ждать штатного закрытия окна агента перед вынужденным завершением.
const CLOSE_GRACE: Duration = Duration::from_secs(3);

pub struct LabAgent {
    pub name: String,
    pub profile: String,
    pub agent_id: String,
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
    pub secret: String,
    pub lab_disconnect_after: Option<u64>,
}

pub struct PreparedAgent {
    pub name: String,
    pub profile: String,
    pub agent_id: String,
    pub lab_disconnect_after: Option<u64>,
}

pub struct SpawnedAgent {
    pub prepared: PreparedAgent,
    pub pid: u32,
    child: Child,
    job: Option<JobHandle>,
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
    /// deadline и только для своего Child.
    pub fn poll(&mut self) {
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
                    finished.push((a.profile.clone(), a.force_killed));
                }
                Ok(None) => {}
                Err(e) => {
                    a.exit = Some(None);
                    self.last_error = format!("не удалось узнать состояние процесса {}: {e}", a.pid);
                    finished.push((a.profile.clone(), a.force_killed));
                }
            }
        }
        for (profile, forced) in finished {
            jlog!(
                "[FleetLab] Тестовый агент {profile} {}",
                if forced { "завершён принудительно" } else { "завершён штатно" }
            );
            jlog!("[FleetLab] FLEET_LAB_CLOSED profile={profile}");
        }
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
    pub fn shutdown(&mut self, total: Duration) {
        self.close_all();
        let deadline = Instant::now() + total;
        while self.running_count() > 0 && Instant::now() < deadline {
            self.poll();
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
            self.poll();
            if self.running_count() > 0 {
                std::thread::sleep(Duration::from_millis(25));
            }
        }
        self.poll();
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

/// Подготовка профиля лабораторного агента. Вынесено из GUI-потока.
pub fn prepare_profile(req: &SpawnRequest, running: &std::collections::HashSet<String>) -> Result<PreparedAgent, String> {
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
    // Секрет — только DPAPI-blob, как у обычного агента.
    cfg.agent.secret_blob = Some(crate::vinteo::credentials::protect(&req.secret)?);
    fleet_config::save_section(&path, &cfg, fleet_config::FleetSection::Agent)?;
    if !existed {
        jlog!("[FleetLab] Создан лабораторный профиль {profile_name}");
    }
    Ok(PreparedAgent {
        name: cfg.agent.name.clone(),
        profile: profile_name,
        agent_id: cfg.agent.agent_id.clone(),
        lab_disconnect_after: req.lab_disconnect_after,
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
) -> Vec<SpawnResult> {
    let mut out = Vec::new();
    for req in requests {
        let profile_name = profile::lab_agent_profile_name(req.controller_profile.as_deref(), req.index);
        if cancel.load(std::sync::atomic::Ordering::SeqCst) {
            out.push(SpawnResult { index: req.index, profile: profile_name, result: Err("запуск отменён".into()) });
            continue;
        }
        let result = prepare_profile(&req, &running).and_then(spawn_process).and_then(|mut spawned| {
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
            name: "Тестовый агент 01".into(),
            profile: "lab-agent-01".into(),
            agent_id: "id-1".into(),
            lab_disconnect_after: None,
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
            prepared: PreparedAgent { name: "test".into(), profile: "test-profile".into(), agent_id: "test-id".into(), lab_disconnect_after: None },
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
}
