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
        #[serde(default)]
        repeated: bool,
    },
    Preview {
        material: String,
    },
    SwitchingStress {
        transitions: u32,
    },
    Metrics {
        checkpoint: String,
    },
    Flicker {
        participant: String,
        duration_ms: u64,
        interval_ms: u64,
        assertion: VisualSpec,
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
    WaitShown {
        participant: Option<String>,
    },
    Reconnect {
        participant: String,
    },
    DisconnectAgent {
        participant: String,
        #[serde(default)]
        during: Option<String>,
        #[serde(default)]
        material: Option<String>,
    },
    RestoreAgentProcess {
        participant: String,
    },
    SetAgentParticipation {
        participant: String,
        enabled: bool,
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
            Self::Preview { .. } => "preview",
            Self::SwitchingStress { .. } => "switching_stress",
            Self::Metrics { .. } => "metrics",
            Self::Flicker { .. } => "flicker",
            Self::Close => "close",
            Self::Next => "next",
            Self::Previous => "previous",
            Self::GoTo { .. } => "go_to",
            Self::Video { .. } => "video",
            Self::WaitVideoPosition { .. } => "wait_video_position",
            Self::Observe { .. } => "observe",
            Self::ForceReset { .. } => "force_reset",
            Self::Restore { .. } => "restore",
            Self::WaitShown { .. } => "wait_shown",
            Self::Reconnect { .. } => "reconnect",
            Self::DisconnectAgent { .. } => "disconnect_agent",
            Self::RestoreAgentProcess { .. } => "restore_agent_process",
            Self::SetAgentParticipation { .. } => "set_agent_participation",
            Self::Expand { .. } => "expand",
            Self::RestoreLayout => "restore_layout",
            Self::Capture { .. } => "capture",
        }
    }

    pub fn is_idempotent(&self) -> bool {
        !matches!(
            self,
            Self::Next
                | Self::Previous
                | Self::Video { .. }
                | Self::DisconnectAgent { .. }
                | Self::RestoreAgentProcess { .. }
        )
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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RenderExpectation {
    pub show_id: u64,
    pub material_sha256: String,
    pub generation: u64,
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
    pub expect_released: bool,
    pub expectations: BTreeMap<String, RenderExpectation>,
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

#[derive(Clone, Debug)]
pub struct DiagnosticContext {
    pub run_id: String,
    pub scenario_id: String,
    pub step_id: String,
    pub expected: String,
    pub actual: String,
    pub elapsed_ms: u64,
}

pub trait ScenarioControl {
    fn wait_ready(&mut self, timeout: Duration) -> Result<StepEvidence, StepFailure>;
    fn execute(&mut self, action: &Action, timeout: Duration) -> Result<StepEvidence, StepFailure>;
    fn recover(&mut self, timeout: Duration) -> Result<StepEvidence, StepFailure>;
    fn capture_expectations(
        &mut self,
        participant: Option<&str>,
        expect_released: bool,
    ) -> Result<BTreeMap<String, RenderExpectation>, StepFailure>;
    fn diagnostics(&mut self, context: &DiagnosticContext) -> Result<serde_json::Value, String>;
    fn record_flicker(&mut self, report: crate::report::FlickerReport);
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
            if let Action::DisconnectAgent { during, material, .. } = &step.action {
                let valid = match during.as_deref() {
                    None | Some("shown") => material.is_none(),
                    Some("close") => material.is_none(),
                    Some("start" | "switch") => material.is_some(),
                    _ => false,
                };
                if !valid {
                    return Err(format!(
                        "{}:{}: disconnect_agent требует during shown/close без material или start/switch с material",
                        scenario.id, step.id
                    ));
                }
            }
            if matches!(step.action, Action::Observe { duration_ms } if duration_ms > 10_000) {
                return Err(format!(
                    "{}:{}: observe duration_ms превышает 10000",
                    scenario.id, step.id
                ));
            }
            if matches!(step.action, Action::SwitchingStress { transitions } if !(1..=100).contains(&transitions)) {
                return Err(format!(
                    "{}:{}: switching-stress допускает 1..=100 переходов",
                    scenario.id, step.id
                ));
            }
            if matches!(step.action, Action::Flicker { duration_ms, interval_ms, .. } if
                !(250..=5_000).contains(&duration_ms) || !(50..=1_000).contains(&interval_ms)) {
                return Err(format!(
                    "{}:{}: flicker duration/interval вне допустимых границ",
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

pub fn expand(file: &ScenarioFile) -> Result<ScenarioFile, String> {
    let mut expanded = file.clone();
    for scenario in &mut expanded.scenarios {
        let mut steps = Vec::new();
        for step in scenario.steps.drain(..) {
            let Action::SwitchingStress { transitions } = step.action else {
                steps.push(step);
                continue;
            };
            for index in 1..=transitions {
                let material = ["pptx", "pdf", "image", "video"][(index - 1) as usize % 4];
                let timeout_ms = match material {
                    "pptx" => 90_000,
                    "video" => 60_000,
                    _ => 20_000,
                };
                steps.push(generated_step(
                    format!("switch-{index:03}"),
                    timeout_ms,
                    Action::Start {
                        material: material.into(),
                        repeated: false,
                    },
                ));
                if index == 4 {
                    steps.push(generated_step(
                        "metrics-warm".into(),
                        20_000,
                        Action::Metrics {
                            checkpoint: "warm".into(),
                        },
                    ));
                }
                if index % 10 == 0 {
                    steps.push(generated_step(
                        format!("repeat-{index:03}"),
                        timeout_ms,
                        Action::Start {
                            material: material.into(),
                            repeated: true,
                        },
                    ));
                }
                if index == 10 || index % 25 == 0 {
                    steps.push(generated_step(
                        format!("metrics-{index:03}"),
                        20_000,
                        Action::Metrics {
                            checkpoint: format!("switch-{index}"),
                        },
                    ));
                    if index % 25 == 0 {
                    let assertion = match material {
                        "pptx" => VisualSpec {
                            kind: crate::visual_assertions::VisualKind::Different,
                            reference: Some("assets/background.png".into()),
                            cover: true,
                            expected_page: Some(1),
                            ..VisualSpec::non_blank()
                        },
                        "pdf" => VisualSpec {
                            expected_page: Some(1),
                            min_render_fraction: Some((0.65, 0.90)),
                            require_full_viewport: true,
                            ..VisualSpec::non_blank()
                        },
                        "image" => VisualSpec {
                            reference: Some("tests/fixtures/3.0/image_1920x1080.png".into()),
                            min_render_fraction: Some((0.80, 0.90)),
                            require_full_viewport: true,
                            ..VisualSpec::reference("tests/fixtures/3.0/image_1920x1080.png", false)
                        },
                        _ => VisualSpec::non_blank(),
                    };
                    steps.push(generated_step(
                        format!("capture-{index:03}"),
                        20_000,
                        Action::Capture {
                            name: format!("checkpoint-{index}"),
                            participant: Some("agent-01".into()),
                            assertion: Some(assertion),
                        },
                    ));
                    }
                }
                if matches!(index, 25 | 77) {
                    steps.push(generated_step(format!("next-{index}"), 20_000, Action::Next));
                    steps.push(generated_step(format!("previous-{index}"), 20_000, Action::Previous));
                    steps.push(generated_step(
                        format!("goto-{index}"),
                        20_000,
                        Action::GoTo { slide: 1 },
                    ));
                }
                if matches!(index, 50) {
                    steps.push(generated_step(format!("next-{index}"), 20_000, Action::Next));
                    steps.push(generated_step(
                        format!("goto-{index}"),
                        20_000,
                        Action::GoTo { slide: 1 },
                    ));
                }
                if index == 25 {
                    steps.push(generated_step(
                        "individual-reset-025".into(),
                        60_000,
                        Action::ForceReset {
                            participant: Some("agent-02".into()),
                        },
                    ));
                    steps.push(generated_step(
                        "individual-restore-025".into(),
                        90_000,
                        Action::Restore {
                            participant: Some("agent-02".into()),
                        },
                    ));
                }
                if index == 40 {
                    steps.push(generated_step("close-040".into(), 60_000, Action::Close));
                }
                if index == 50 {
                    steps.push(generated_step(
                        "group-reset-050".into(),
                        60_000,
                        Action::ForceReset { participant: None },
                    ));
                }
                if index == 60 {
                    steps.push(generated_step(
                        "reconnect-060".into(),
                        60_000,
                        Action::Reconnect {
                            participant: "agent-01".into(),
                        },
                    ));
                }
            }
        }
        scenario.steps = steps;
    }
    validate(&expanded)?;
    Ok(expanded)
}

fn generated_step(id: String, timeout_ms: u64, action: Action) -> Step {
    Step {
        id,
        timeout_ms,
        required: true,
        expect: String::new(),
        action,
    }
}

pub fn load(path: &std::path::Path) -> Result<ScenarioFile, String> {
    let text =
        std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let file: ScenarioFile =
        serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))?;
    validate(&file)?;
    Ok(file)
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switching_stress_expands_to_exactly_hundred_material_changes() {
        let file = ScenarioFile {
            schema: 1,
            suite: "switching-stress".into(),
            continue_on_error: false,
            scenarios: vec![Scenario {
                id: "stress".into(),
                steps: vec![Step {
                    id: "switches".into(),
                    timeout_ms: 20_000,
                    required: true,
                    expect: String::new(),
                    action: Action::SwitchingStress { transitions: 100 },
                }],
            }],
        };
        let expanded = expand(&file).unwrap();
        let starts = expanded.scenarios[0]
            .steps
            .iter()
            .filter(|step| matches!(
                step.action,
                Action::Start {
                    repeated: false,
                    ..
                }
            ))
            .count();
        assert_eq!(starts, 100);
        assert_eq!(
            expanded.scenarios[0]
                .steps
                .iter()
                .filter(|step| matches!(step.action, Action::Metrics { .. }))
                .count(),
            6
        );
        assert!(expanded.scenarios[0].steps.len() <= 256);
        let mut current = None;
        for step in &expanded.scenarios[0].steps {
            match &step.action {
                Action::Start { material, .. } => current = Some(material.as_str()),
                Action::Next | Action::Previous | Action::GoTo { .. } => {
                    assert!(matches!(current, Some("pptx") | Some("pdf")), "{}: навигация не относится к {current:?}", step.id);
                }
                _ => {}
            }
        }
        assert!(expanded.scenarios[0].steps.iter().any(|step| step.id == "next-77"));

        let mut short = file;
        short.scenarios[0].steps[0].action = Action::SwitchingStress { transitions: 20 };
        validate(&short).unwrap();
        let expanded = expand(&short).unwrap();
        assert_eq!(expanded.scenarios[0].steps.iter().filter(|step| {
            matches!(step.action, Action::Start { repeated: false, .. })
        }).count(), 20);
    }

    #[test]
    fn fault_injection_fixture_uses_bounded_explicit_actions() {
        let file: ScenarioFile = serde_json::from_str(include_str!(
            "../../../tests/fixtures/visual-lab/fault-injection.json"
        ))
        .unwrap();
        validate(&file).unwrap();
        let steps = file.scenarios.iter().flat_map(|scenario| &scenario.steps);
        assert_eq!(
            steps.filter(|step| matches!(step.action, Action::DisconnectAgent { .. })).count(),
            3
        );
    }

    #[test]
    fn agent_session_fixture_covers_fault_restore_and_release() {
        let file: ScenarioFile = serde_json::from_str(include_str!(
            "../../../tests/fixtures/visual-lab/agent-session.json"
        ))
        .unwrap();
        validate(&file).unwrap();
        let steps: Vec<_> = file.scenarios.iter().flat_map(|scenario| &scenario.steps).collect();
        assert!(steps.iter().any(|step| matches!(step.action, Action::DisconnectAgent { .. })));
        assert!(steps.iter().any(|step| matches!(step.action, Action::RestoreAgentProcess { .. })));
        assert!(steps.iter().any(|step| matches!(step.action, Action::ForceReset { participant: Some(_) })));
        assert!(steps.iter().any(|step| matches!(step.action, Action::Close)));
    }

    #[test]
    fn reconciliation_fixture_preserves_participation_and_checks_reset_release() {
        let file: ScenarioFile = serde_json::from_str(include_str!(
            "../../../tests/fixtures/visual-lab/reconciliation.json"
        ))
        .unwrap();
        validate(&file).unwrap();
        let steps: Vec<_> = file.scenarios.iter().flat_map(|scenario| &scenario.steps).collect();
        assert!(steps.iter().any(|step| matches!(step.action, Action::DisconnectAgent { .. })));
        assert!(steps.iter().any(|step| matches!(step.action, Action::RestoreAgentProcess { .. })));
        assert!(steps.iter().any(|step| matches!(step.action, Action::Restore { participant: Some(_) })));
        assert!(steps.iter().any(|step| matches!(step.action, Action::ForceReset { participant: Some(_) })));
        assert!(steps.iter().all(|step| !matches!(step.action, Action::SetAgentParticipation { .. })));
        assert!(steps.iter().any(|step| matches!(step.action, Action::Close)));
    }

    #[test]
    fn automatic_reconciliation_observes_recovery_without_compensating_commands() {
        let file: ScenarioFile = serde_json::from_str(include_str!(
            "../../../tests/fixtures/visual-lab/automatic-reconciliation.json"
        ))
        .unwrap();
        validate(&file).unwrap();
        let steps = &file.scenarios[0].steps;
        let restart = steps.iter().position(|step| step.id == "restart-first-pse").unwrap();
        let recovered = steps.iter().position(|step| step.id == "automatic-current-image").unwrap();
        assert!(steps[..restart].iter().any(|step| matches!(step.action, Action::DisconnectAgent { .. })));
        assert!(steps[restart + 1..recovered].iter().all(|step| matches!(step.action, Action::WaitShown { .. })));
        assert!(steps[..=recovered].iter().all(|step| !matches!(
            step.action,
            Action::Restore { .. }
                | Action::ForceReset { .. }
                | Action::SetAgentParticipation { .. }
        )));
        assert!(steps[recovered + 1..].iter().any(|step| matches!(step.action, Action::Start { .. })));
        assert!(steps.iter().any(|step| matches!(step.action, Action::Close)));
    }
}
