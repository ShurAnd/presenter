//! Нейтральные правила имён и путей профилей Presentator.

use std::path::{Path, PathBuf};

use crate::CONFIG_FILE;

pub const PROFILES_DIR: &str = "profiles";
pub const MAX_PROFILE_NAME: usize = 48;

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct CliOptions {
    pub profile: Option<String>,
    pub auto_connect: bool,
    pub lab: bool,
    pub lab_agents: Option<usize>,
    pub lab_port: Option<u16>,
    /// Лабораторная авто-остановка сети через N секунд (проверка статуса Offline).
    pub lab_disconnect_after: Option<u64>,
    pub visual_lab: Option<PathBuf>,
    pub visual_lab_participant: Option<String>,
    pub visual_lab_engines: Option<String>,
}

pub fn dir_for(root: &Path, name: &str) -> PathBuf {
    root.join(PROFILES_DIR).join(name)
}

/// Разбор лабораторных аргументов. Неизвестные значения — понятная ошибка,
/// а не тихий запуск другого профиля.
pub fn parse_args(args: &[String]) -> Result<CliOptions, String> {
    let mut out = CliOptions::default();
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        let take_value = |i: &mut usize| -> Result<String, String> {
            *i += 1;
            args.get(*i).cloned().ok_or_else(|| format!("для {} нужно значение", args[*i - 1]))
        };
        match arg.as_str() {
            "--profile" => out.profile = Some(take_value(&mut i)?),
            "--auto-connect" => out.auto_connect = true,
            "--lab" => out.lab = true,
            "--lab-agents" => {
                let v = take_value(&mut i)?;
                let n: usize = v.parse().map_err(|_| format!("--lab-agents: ожидается число, получено «{v}»"))?;
                if !(1..=10).contains(&n) {
                    return Err("--lab-agents: допустимо от 1 до 10".into());
                }
                out.lab_agents = Some(n);
            }
            "--lab-port" => {
                let v = take_value(&mut i)?;
                let p: u16 = v.parse().map_err(|_| format!("--lab-port: ожидается порт 1..65535, получено «{v}»"))?;
                if p == 0 {
                    return Err("--lab-port: порт не может быть нулевым".into());
                }
                out.lab_port = Some(p);
            }
            "--lab-disconnect-after" => {
                let v = take_value(&mut i)?;
                let n: u64 = v.parse().map_err(|_| format!("--lab-disconnect-after: ожидается число секунд, получено «{v}»"))?;
                if !(1..=3600).contains(&n) {
                    return Err("--lab-disconnect-after: допустимо от 1 до 3600 секунд".into());
                }
                out.lab_disconnect_after = Some(n);
            }
            "--visual-lab" => out.visual_lab = Some(PathBuf::from(take_value(&mut i)?)),
            "--visual-lab-participant" => out.visual_lab_participant = Some(take_value(&mut i)?),
            "--visual-lab-engines" => out.visual_lab_engines = Some(take_value(&mut i)?),
            other if other.starts_with("--profile=") => out.profile = Some(other["--profile=".len()..].to_string()),
            other if other.starts_with("--lab-agents=") => {
                let v = &other["--lab-agents=".len()..];
                let n: usize = v.parse().map_err(|_| format!("--lab-agents: ожидается число, получено «{v}»"))?;
                if !(1..=10).contains(&n) {
                    return Err("--lab-agents: допустимо от 1 до 10".into());
                }
                out.lab_agents = Some(n);
            }
            other if other.starts_with("--lab-port=") => {
                let v = &other["--lab-port=".len()..];
                let p: u16 = v.parse().map_err(|_| format!("--lab-port: ожидается порт 1..65535, получено «{v}»"))?;
                if p == 0 {
                    return Err("--lab-port: порт не может быть нулевым".into());
                }
                out.lab_port = Some(p);
            }
            other if other.starts_with("--lab-disconnect-after=") => {
                let v = &other["--lab-disconnect-after=".len()..];
                let n: u64 = v.parse().map_err(|_| format!("--lab-disconnect-after: ожидается число секунд, получено «{v}»"))?;
                if !(1..=3600).contains(&n) {
                    return Err("--lab-disconnect-after: допустимо от 1 до 3600 секунд".into());
                }
                out.lab_disconnect_after = Some(n);
            }
            other if other.starts_with("--visual-lab=") => out.visual_lab = Some(PathBuf::from(&other["--visual-lab=".len()..])),
            other if other.starts_with("--visual-lab-participant=") => out.visual_lab_participant = Some(other["--visual-lab-participant=".len()..].to_string()),
            other if other.starts_with("--visual-lab-engines=") => out.visual_lab_engines = Some(other["--visual-lab-engines=".len()..].to_string()),
            _ => {}
        }
        i += 1;
    }
    if let Some(p) = &out.profile {
        validate_name(p)?;
    }
    if out.lab_disconnect_after.is_some() && !out.lab {
        return Err("--lab-disconnect-after доступен только вместе с --lab".into());
    }
    if out.visual_lab.is_some() {
        if !out.lab {
            return Err("--visual-lab доступен только вместе с --lab".into());
        }
        let participant = out.visual_lab_participant.as_deref().unwrap_or_default();
        if participant != "controller" && !matches!(participant, "agent-01" | "agent-02" | "agent-03") {
            return Err("--visual-lab требует --visual-lab-participant controller|agent-01|agent-02|agent-03".into());
        }
        if out.lab_agents.is_some_and(|count| count > 3) {
            return Err("--visual-lab поддерживает не более трёх Agent".into());
        }
    } else if out.visual_lab_participant.is_some() || out.visual_lab_engines.is_some() {
        return Err("параметры Visual Lab participant/engines требуют --visual-lab".into());
    }
    Ok(out)
}

/// Профиль уже существует под другим регистром — это конфликт на
/// регистронезависимой файловой системе.
pub fn check_case_collision(profiles_root: &Path, name: &str) -> Result<(), String> {
    let Ok(entries) = std::fs::read_dir(profiles_root) else { return Ok(()) };
    for entry in entries.flatten() {
        let existing = entry.file_name().to_string_lossy().into_owned();
        if existing.eq_ignore_ascii_case(name) && existing != name {
            return Err(format!(
                "профиль «{name}» конфликтует по регистру с существующим «{existing}»; используйте точное имя"
            ));
        }
    }
    Ok(())
}

/// Допустимое имя профиля: ASCII-буквы/цифры, дефис и подчёркивание.
pub fn validate_name(name: &str) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("имя профиля не может быть пустым".into());
    }
    if name.len() > MAX_PROFILE_NAME {
        return Err(format!("имя профиля длиннее {MAX_PROFILE_NAME} символов"));
    }
    if name == "." || name == ".." {
        return Err("недопустимое имя профиля".into());
    }
    if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err("в имени профиля допустимы только латинские буквы, цифры, «-» и «_»".into());
    }
    if !name.chars().next().is_some_and(|c| c.is_ascii_alphanumeric()) {
        return Err("имя профиля должно начинаться с буквы или цифры".into());
    }
    const RESERVED: [&str; 22] = [
        "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9",
        "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
    ];
    if RESERVED.iter().any(|r| name.eq_ignore_ascii_case(r)) {
        return Err(format!("имя «{name}» зарезервировано Windows"));
    }
    Ok(())
}

/// Пути профиля без обращения к глобальному состоянию — для тестов и стенда.
pub fn paths_for(root: &Path, name: &str) -> Result<ProfilePaths, String> {
    validate_name(name)?;
    let dir = dir_for(root, name);
    Ok(ProfilePaths { dir })
}

#[derive(Clone, Debug)]
pub struct ProfilePaths {
    pub dir: PathBuf,
}

#[allow(dead_code)]
impl ProfilePaths {
    pub fn fleet_settings(&self) -> PathBuf {
        self.dir.join("fleet_settings.json")
    }
    pub fn fleet_identity(&self) -> PathBuf {
        self.dir.join("fleet_identity.json")
    }
    pub fn fleet_trust(&self) -> PathBuf {
        self.dir.join("fleet_trust.json")
    }
    pub fn recovery_state(&self) -> PathBuf {
        self.dir.join("fleet_active_show.json")
    }
    pub fn app_settings(&self) -> PathBuf {
        self.dir.join(CONFIG_FILE)
    }
    pub fn journal(&self) -> PathBuf {
        self.dir.join("presentator.log")
    }
    pub fn cache(&self) -> PathBuf {
        self.dir.join("cache")
    }
    pub fn files(&self) -> PathBuf {
        self.dir.join("files")
    }
    /// Блокировка единственного экземпляра профиля.
    pub fn instance_lock(&self) -> PathBuf {
        self.dir.join("instance.lock")
    }
}

impl ProfilePaths {
    pub fn ensure(&self) -> Result<(), String> {
        std::fs::create_dir_all(&self.dir).map_err(|e| format!("не удалось создать профиль: {e}"))?;
        std::fs::create_dir_all(self.cache()).map_err(|e| format!("не удалось создать кэш профиля: {e}"))?;
        Ok(())
    }
}

pub fn instance_lock_path(root: &Path, name: &str) -> PathBuf {
    dir_for(root, name).join("instance.lock")
}

/// Имя дочернего лабораторного профиля. Пространство имён родительского
/// Controller-профиля не даёт двум стендам конфликтовать.
pub fn lab_agent_profile_name(controller_profile: Option<&str>, index: usize) -> String {
    match controller_profile {
        Some(parent) if !parent.is_empty() => {
            let legacy = format!("{parent}-lab-agent-{index:02}");
            if legacy.len() <= MAX_PROFILE_NAME {
                return legacy;
            }
            // Длинное имя Controller: стабильный хвост из хеша, чтобы разные
            // родители с одинаковым префиксом не получали один дочерний профиль.
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            parent.hash(&mut h);
            let hash = h.finish() as u32;
            let suffix = format!("-{index:02}-{hash:08x}");
            let keep = MAX_PROFILE_NAME.saturating_sub(suffix.len());
            let prefix: String = parent.chars().take(keep).collect();
            format!("{prefix}{suffix}")
        }
        _ => format!("lab-agent-{index:02}"),
    }
}

pub fn lab_agent_display_name(index: usize) -> String {
    format!("Тестовый агент {index:02}")
}
