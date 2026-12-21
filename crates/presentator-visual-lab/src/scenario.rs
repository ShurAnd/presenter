use crate::report::{OutcomeStatus, PerformanceReport};
use crate::visual_assertions::{VisualAssessment, VisualSpec};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScenarioFile {
    pub schema: u32,
    pub suite: String,
    #[serde(default)]
    pub continue_on_error: bool,
    pub scenarios: Vec<Scenario>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    pub id: String,
    pub steps: Vec<Step>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub id: String,
    #[serde(default = "default_timeout")]
    pub timeout_ms: u64,
    #[serde(default = "default_required")]
    pub required: bool,
    #[serde(default)]
    pub expect: String,
    #[serde(flatten)]
    pub action: Action,
}

fn default_timeout() -> u64 {
    20_000
}
fn default_required() -> bool {
    true
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", content = "params", rename_all = "snake_case")]
pub enum Action {
    WaitReady,
    AddMaterial {
        path: PathBuf,
        name: String,
    },
    Start {
        material: String,
    },
    Close,
    Next,
    Previous,
    GoTo {
        slide: u32,
    },
    Video {
        control: String,
    },
    WaitVideoPosition {
        minimum_seconds: f64,
    },
    Observe {
        duration_ms: u64,
    },
    ForceReset {
        participant: Option<String>,
    },
    Restore {
        participant: Option<String>,
    },
    Reconnect {
        participant: String,
    },
    Expand {
        participant: String,
    },
    RestoreLayout,
    Capture {
        name: String,
        participant: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        assertion: Option<VisualSpec>,
    },
}

impl Action {
    pub fn name(&self) -> &'static str {
        match self {
            Self::WaitReady => "wait_ready",
            Self::AddMaterial { .. } => "add_material",
            Self::Start { .. } => "start",
            Self::Close => "close",
            Self::Next => "next",
            Self::Previous => "previous",
            Self::GoTo { .. } => "go_to",
            Self::Video { .. } => "video",
            Self::WaitVideoPosition { .. } => "wait_video_position",
            Self::Observe { .. } => "observe",
            Self::ForceReset { .. } => "force_reset",
            Self::Restore { .. } => "restore",
            Self::Reconnect { .. } => "reconnect",
            Self::Expand { .. } => "expand",
            Self::RestoreLayout => "restore_layout",
            Self::Capture { .. } => "capture",
        }
    }

    pub fn is_idempotent(&self) -> bool {
        !matches!(self, Self::Next | Self::Previous | Self::Video { .. })
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct StepEvidence {
    pub actual: String,
    #[serde(default)]
    pub identities: BTreeMap<String, String>,
    #[serde(default)]
    pub screenshots: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct CaptureRequest {
    pub run_dir: PathBuf,
    pub run_id: String,
    pub scenario_id: String,
    pub step_id: String,
    pub name: String,
    pub participant: Option<String>,
    pub assertion: Option<VisualSpec>,
}

#[derive(Clone, Debug)]
pub struct CaptureOutcome {
    pub evidence: StepEvidence,
    pub assessments: Vec<VisualAssessment>,
}

#[derive(Clone, Debug)]
pub struct StepFailure {
    pub status: OutcomeStatus,
    pub diagnostic: String,
    pub evidence: StepEvidence,
    pub assessments: Vec<VisualAssessment>,
}

impl StepFailure {
    pub fn fail(diagnostic: impl Into<String>) -> Self {
        Self {
            status: OutcomeStatus::Fail,
            diagnostic: diagnostic.into(),
            evidence: StepEvidence::default(),
            assessments: Vec::new(),
        }
    }

    pub fn unknown(diagnostic: impl Into<String>) -> Self {
        Self {
            status: OutcomeStatus::Unknown,
            diagnostic: diagnostic.into(),
            evidence: StepEvidence::default(),
            assessments: Vec::new(),
        }
    }

    pub fn unconfirmed(diagnostic: impl Into<String>) -> Self {
        Self {
            status: OutcomeStatus::Unconfirmed,
            diagnostic: diagnostic.into(),
            evidence: StepEvidence::default(),
            assessments: Vec::new(),
        }
    }
}

pub trait ScenarioControl {
    fn wait_ready(&mut self, timeout: Duration) -> Result<StepEvidence, StepFailure>;
    fn execute(&mut self, action: &Action, timeout: Duration) -> Result<StepEvidence, StepFailure>;
    fn recover(&mut self, timeout: Duration) -> Result<StepEvidence, StepFailure>;
    fn performance(&self) -> PerformanceReport;
}

pub fn validate(file: &ScenarioFile) -> Result<(), String> {
    if file.schema != 1 {
        return Err(format!("scenario schema {} не поддерживается", file.schema));
    }
    if file.scenarios.is_empty() || file.scenarios.len() > 64 {
        return Err("scenario file должен содержать 1..64 сценария".into());
    }
    let mut scenario_ids = std::collections::HashSet::new();
    let mut step_ids = std::collections::HashSet::new();
    let mut captures = 0usize;
    for scenario in &file.scenarios {
        if scenario.id.is_empty() || !scenario_ids.insert(&scenario.id) {
            return Err(format!("duplicate/empty scenario id: {:?}", scenario.id));
        }
        if scenario.steps.is_empty() || scenario.steps.len() > 256 {
            return Err(format!(
                "scenario {} должен содержать 1..256 шагов",
                scenario.id
            ));
        }
        for step in &scenario.steps {
            if step.id.is_empty() || !step_ids.insert((&scenario.id, &step.id)) {
                return Err(format!(
                    "duplicate/empty step id: {}:{}",
                    scenario.id, step.id
                ));
            }
            if !(50..=120_000).contains(&step.timeout_ms) {
                return Err(format!(
                    "{}:{}: timeout_ms вне 50..120000",
                    scenario.id, step.id
                ));
            }
            if matches!(step.action, Action::Observe { duration_ms } if duration_ms > 5_000) {
                return Err(format!(
                    "{}:{}: observe duration_ms превышает 5000",
                    scenario.id, step.id
                ));
            }
            if matches!(step.action, Action::Capture { .. }) {
                captures += 1;
            }
        }
    }
    if captures > 256 {
        return Err("scenario file превышает лимит 256 captures".into());
    }
    Ok(())
}

pub fn load(path: &std::path::Path) -> Result<ScenarioFile, String> {
    let text =
        std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let file: ScenarioFile =
        serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))?;
    validate(&file)?;
    Ok(file)
}
