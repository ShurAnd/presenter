//! Независимые профили экземпляров Presentator.
//!
//! Без `--profile` используются прежние пути (`%APPDATA%\presenter\...`), поэтому
//! обычный запуск и Classic не меняются. С профилем все данные экземпляра живут
//! в `%APPDATA%\presenter\profiles\<имя>\`. Правила путей находятся в
//! `presentator-storage`; composition владеет выбором базового каталога и init.

use crate::storage::lockfile::{self, FileLock};
use std::path::PathBuf;
use std::sync::OnceLock;

pub(crate) use presentator_storage::profile::{
    check_case_collision, dir_for, instance_lock_path, lab_agent_display_name,
    lab_agent_profile_name, parse_args, paths_for, validate_name, CliOptions, ProfilePaths,
    PROFILES_DIR,
};
#[cfg(test)]
pub(crate) use presentator_storage::profile::MAX_PROFILE_NAME;

#[derive(Clone, Debug)]
struct ProfileState {
    cli: CliOptions,
    name: Option<String>,
    dir: PathBuf,
}

static STATE: OnceLock<ProfileState> = OnceLock::new();

pub(crate) fn base_root() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(crate::app_dir)
        .join("presenter")
}

/// Каталог данных текущего экземпляра (профиля или прежний общий).
pub(crate) fn data_dir() -> PathBuf {
    STATE.get().map(|s| s.dir.clone()).unwrap_or_else(base_root)
}

pub(crate) fn paths() -> ProfilePaths {
    ProfilePaths { dir: data_dir() }
}

pub(crate) fn name() -> Option<&'static str> {
    STATE.get().and_then(|s| s.name.as_deref())
}

pub(crate) fn is_active() -> bool {
    name().is_some()
}

/// Явно включённый лабораторный режим (`--lab`). Только он открывает кнопки
/// имитации сетевых неисправностей и автозапуск стенда.
pub(crate) fn is_lab() -> bool {
    STATE.get().is_some_and(|s| s.cli.lab)
}

pub(crate) fn auto_connect() -> bool {
    STATE.get().is_some_and(|s| s.cli.auto_connect)
}

pub(crate) fn cli() -> CliOptions {
    STATE.get().map(|s| s.cli.clone()).unwrap_or_default()
}

/// Инициализация один раз в самом начале `main`, до журнала и конфигурации.
pub(crate) fn init(args: &[String]) -> Result<(), String> {
    let cli = parse_args(args)?;
    let root = base_root();
    let profiles_root = root.join(PROFILES_DIR);
    let (name, dir) = match &cli.profile {
        Some(name) => {
            validate_name(name)?;
            check_case_collision(&profiles_root, name)?;
            let dir = dir_for(&root, name);
            std::fs::create_dir_all(&dir).map_err(|e| format!("не удалось создать профиль «{name}»: {e}"))?;
            // Кэш и рабочие файлы будущих этапов живут внутри профиля.
            let _ = std::fs::create_dir_all(dir.join("cache"));
            (Some(name.clone()), dir)
        }
        None => (None, root),
    };
    let state = ProfileState { cli, name, dir };
    let _ = STATE.set(state);
    Ok(())
}

/// Блокировка единственного экземпляра профиля. Без профиля не используется:
/// прежний запуск нескольких копий Classic сохраняется.
pub(crate) struct InstanceLock {
    _lock: FileLock,
}

/// Занят ли профиль другим живым экземпляром. Блокировка — системный mutex,
/// поэтому проверка не оставляет за собой файлов и не зависит от PID.
pub(crate) fn instance_is_locked(root: &std::path::Path, name: &str) -> bool {
    lockfile::is_locked(&instance_lock_path(root, name))
}

pub(crate) fn acquire_instance_lock() -> Result<Option<InstanceLock>, String> {
    let Some(name) = name() else { return Ok(None) };
    let dir = data_dir();
    match FileLock::acquire(&dir.join("instance")) {
        Ok(lock) => Ok(Some(InstanceLock { _lock: lock })),
        Err(_) => Err(format!(
            "профиль «{name}» уже используется другим экземпляром Presentator. \
             Закройте его или выберите другой --profile."
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::Duration;

    fn temp_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("presentator_profile_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn invalid_profile_names_are_rejected() {
        for bad in ["", "..", ".", "a/b", "a\\b", "C:", "con", "LPT1", "имя", "a b", "-x", "x.", "a".repeat(49).as_str()] {
            assert!(validate_name(bad).is_err(), "должно быть отклонено: {bad:?}");
        }
        for good in ["lab-controller", "lab_agent_01", "A1", "agent-10"] {
            assert!(validate_name(good).is_ok(), "должно быть допустимо: {good:?}");
        }
    }

    #[test]
    fn profiles_have_independent_directories() {
        let root = temp_root("paths");
        let a = paths_for(&root, "lab-agent-01").unwrap();
        let b = paths_for(&root, "lab-agent-02").unwrap();
        a.ensure().unwrap();
        b.ensure().unwrap();
        assert_ne!(a.dir, b.dir);
        assert_ne!(a.fleet_settings(), b.fleet_settings());
        assert_ne!(a.app_settings(), b.app_settings());
        assert_ne!(a.journal(), b.journal());
        assert!(a.dir.starts_with(root.join(PROFILES_DIR)));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn case_collision_is_detected() {
        let root = temp_root("case");
        let profiles = root.join(PROFILES_DIR);
        std::fs::create_dir_all(profiles.join("lab-agent-01")).unwrap();
        assert!(check_case_collision(&profiles, "lab-agent-01").is_ok());
        assert!(check_case_collision(&profiles, "Lab-Agent-01").is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn lab_agent_names_are_namespaced_and_stable() {
        assert_eq!(lab_agent_profile_name(None, 1), "lab-agent-01");
        assert_eq!(lab_agent_profile_name(Some("lab-controller"), 3), "lab-controller-lab-agent-03");
        let long_a = "a".repeat(MAX_PROFILE_NAME);
        let long_b = format!("{}{}", "a".repeat(MAX_PROFILE_NAME - 1), "b");
        let a = lab_agent_profile_name(Some(&long_a), 10);
        let b = lab_agent_profile_name(Some(&long_b), 10);
        assert!(a.len() <= MAX_PROFILE_NAME);
        assert!(b.len() <= MAX_PROFILE_NAME);
        assert!(validate_name(&a).is_ok());
        assert!(validate_name(&b).is_ok());
        assert_ne!(a, b, "длинные имена Controller дают разные дочерние профили");
        assert_eq!(a, lab_agent_profile_name(Some(&long_a), 10), "имя стабильно");
        assert_eq!(lab_agent_display_name(2), "Тестовый агент 02");
    }

    #[test]
    fn cli_parsing_keeps_old_invocations_working() {
        let none = parse_args(&["--mode".into(), "classic".into()]).unwrap();
        assert!(none.profile.is_none() && !none.lab && none.lab_agents.is_none());
        let lab = parse_args(&[
            "--mode".into(), "controller".into(), "--profile".into(), "lab-controller".into(),
            "--lab".into(), "--lab-agents".into(), "3".into(), "--lab-port".into(), "15901".into(),
        ])
        .unwrap();
        assert_eq!(lab.profile.as_deref(), Some("lab-controller"));
        assert_eq!(lab.lab_agents, Some(3));
        assert_eq!(lab.lab_port, Some(15901));
        assert!(lab.lab);
        assert!(parse_args(&["--profile".into(), "../x".into()]).is_err());
        assert!(parse_args(&["--lab-agents".into(), "11".into()]).is_err());
        assert!(parse_args(&["--lab-port".into(), "0".into()]).is_err());
        assert!(parse_args(&["--profile".into()]).is_err());
        assert!(parse_args(&["--lab-disconnect-after".into(), "5".into()]).is_err(), "без --lab нельзя");
        let disconnect = parse_args(&["--lab".into(), "--lab-disconnect-after".into(), "5".into()]).unwrap();
        assert_eq!(disconnect.lab_disconnect_after, Some(5));
    }

    #[test]
    fn two_profiles_keep_independent_fleet_settings_and_agent_ids() {
        let root = temp_root("isolated");
        let a = paths_for(&root, "lab-agent-01").unwrap();
        let b = paths_for(&root, "lab-agent-02").unwrap();
        a.ensure().unwrap();
        b.ensure().unwrap();
        let mut ca = crate::fleet::FleetConfig::default();
        ca.agent.agent_id = "id-a".into();
        ca.agent.name = "Тестовый агент 01".into();
        ca.agent.server = "127.0.0.1".into();
        ca.agent.secret_blob = Some("dpapi-blob-a".into());
        let mut cb = crate::fleet::FleetConfig::default();
        cb.agent.agent_id = "id-b".into();
        cb.agent.name = "Тестовый агент 02".into();
        cb.agent.server = "127.0.0.1".into();
        cb.agent.secret_blob = Some("dpapi-blob-b".into());
        crate::fleet::config::save_section(&a.fleet_settings(), &ca, crate::fleet::config::FleetSection::Agent, &presentator_platform_windows::WindowsFileLockProvider).unwrap();
        crate::fleet::config::save_section(&b.fleet_settings(), &cb, crate::fleet::config::FleetSection::Agent, &presentator_platform_windows::WindowsFileLockProvider).unwrap();
        let la = crate::fleet::config::load_from(&a.fleet_settings());
        let lb = crate::fleet::config::load_from(&b.fleet_settings());
        assert_eq!(la.agent.agent_id, "id-a");
        assert_eq!(lb.agent.agent_id, "id-b");
        assert_ne!(la.agent.agent_id, lb.agent.agent_id);
        // Повторная загрузка A не меняет AgentId.
        let mut again = crate::fleet::config::load_from(&a.fleet_settings());
        assert!(!again.ensure_agent_id());
        assert_eq!(again.agent.agent_id, "id-a");
        // Открытый JSON содержит только DPAPI-blob, не секрет.
        let text = std::fs::read_to_string(a.fleet_settings()).unwrap();
        assert!(text.contains("dpapi-blob-a"));
        assert!(!text.contains("secret_plain"));
        // Журналы профилей не смешиваются.
        assert_ne!(crate::diagnostics::journal::path_for(&a.dir), crate::diagnostics::journal::path_for(&b.dir));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn same_profile_cannot_be_locked_twice() {
        let root = temp_root("lock");
        let p = paths_for(&root, "lab-controller").unwrap();
        p.ensure().unwrap();
        let lock_target = p.dir.join("instance");
        let held = crate::storage::lockfile::FileLock::acquire_with(&lock_target, Duration::from_millis(50)).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let target = lock_target.clone();
        let root2 = root.clone();
        let probe = std::thread::spawn(move || {
            let locked = instance_is_locked(&root2, "lab-controller");
            let second = crate::storage::lockfile::FileLock::acquire_with(&target, Duration::from_millis(50));
            tx.send((locked, second.is_err())).unwrap();
        });
        let (locked, blocked) = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        probe.join().unwrap();
        assert!(locked);
        assert!(blocked);
        drop(held);
        assert!(!instance_is_locked(&root, "lab-controller"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn new_profile_does_not_copy_vinteo_or_working_servers() {
        let root = temp_root("safe_defaults");
        let p = paths_for(&root, "lab-agent-01").unwrap();
        p.ensure().unwrap();
        assert!(!p.dir.join("vinteo_settings.json").exists(), "Vinteo не копируется");
        let cfg = crate::fleet::FleetConfig::default();
        assert!(cfg.agent.server.is_empty());
        assert!(cfg.agent.agent_id.is_empty());
        assert!(cfg.agent.secret_blob.is_none());
        let app: crate::Config = crate::Config::default();
        assert!(app.servers.is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }
}
