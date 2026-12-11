use presentator_core::material::MaterialKind;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct PrepTask {
    pub item_id: u64,
    pub sha256: String,
    pub size: u64,
    pub kind: MaterialKind,
    pub name: String,
    pub path: PathBuf,
    pub expected: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PrepStatus {
    pub completed: u32,
    pub expected: u32,
    pub complete: bool,
    pub failed: bool,
    pub deferred: bool,
}

impl PrepStatus {
    pub fn label(&self) -> String {
        if self.failed {
            return "ошибка подготовки".into();
        }
        if self.complete {
            return "миниатюры готовы".into();
        }
        if self.deferred {
            return "подготовка отложена".into();
        }
        if self.expected > 0 {
            return format!("{}/{}", self.completed, self.expected);
        }
        "подготовка".into()
    }
}
