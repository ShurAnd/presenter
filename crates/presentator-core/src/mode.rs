/// Режим запуска приложения.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum AppMode {
    #[default]
    Controller,
    Agent,
}

impl AppMode {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            // Совместимый устаревший алиас: отдельного режима Classic больше нет.
            "" | "classic" | "controller" => Ok(AppMode::Controller),
            "agent" => Ok(AppMode::Agent),
            other => Err(format!("неизвестный режим «{other}»: допустимы controller и agent")),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            AppMode::Controller => "controller",
            AppMode::Agent => "agent",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            AppMode::Controller => "Controller — полный функционал Presentator и управление агентами",
            AppMode::Agent => "Agent — управляемое устройство",
        }
    }
}
