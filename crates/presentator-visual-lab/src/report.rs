use crate::visual_assertions::VisualAssessment;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum OutcomeStatus {
    Pass,
    Fail,
    Recovered,
    Unconfirmed,
    Unknown,
    Skip,
    NotTested,
}

impl OutcomeStatus {
    pub fn prevents_success(self) -> bool {
        matches!(
            self,
            Self::Fail | Self::Unconfirmed | Self::Unknown | Self::NotTested
        )
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StepResult {
    pub id: String,
    pub action: String,
    pub expected: String,
    pub status: OutcomeStatus,
    pub actual: String,
    pub elapsed_ms: u64,
    pub identities: BTreeMap<String, String>,
    pub diagnostic: Option<String>,
    pub screenshots: Vec<String>,
    pub visual_assertions: Vec<VisualAssessment>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ScenarioResult {
    pub id: String,
    pub status: OutcomeStatus,
    pub elapsed_ms: u64,
    pub steps: Vec<StepResult>,
    pub diagnostic: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PerformanceReport {
    pub startup_ms: Option<u64>,
    pub time_to_ready_ms: Option<u64>,
    pub idle_cpu_seconds_10s: Option<f64>,
    pub idle_memory_bytes: Option<u64>,
    pub image_prepare_ms: Option<u64>,
    pub pdf_prepare_ms: Option<u64>,
    pub resize_ms: Option<u64>,
    pub first_quality_frame_ms: Option<u64>,
    pub capture_ms: Option<u64>,
    pub visual_diff_ms: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Results {
    pub schema: u32,
    pub run_id: String,
    pub suite: String,
    pub status: OutcomeStatus,
    pub started_at_ms: u64,
    pub finished_at_ms: u64,
    pub elapsed_ms: u64,
    pub process_restarts: u32,
    pub repeated_actions: u32,
    pub timeouts: u32,
    pub waiting_ms: u64,
    pub scenarios: Vec<ScenarioResult>,
    pub performance: PerformanceReport,
}

impl Results {
    pub fn new(run_id: String, suite: String, performance: PerformanceReport) -> Self {
        Self {
            schema: 1,
            run_id,
            suite,
            status: OutcomeStatus::NotTested,
            started_at_ms: now_ms(),
            finished_at_ms: 0,
            elapsed_ms: 0,
            process_restarts: 0,
            repeated_actions: 0,
            timeouts: 0,
            waiting_ms: 0,
            scenarios: Vec::new(),
            performance,
        }
    }

    pub fn finish(&mut self, started: std::time::Instant) {
        self.finished_at_ms = now_ms();
        self.elapsed_ms = started.elapsed().as_millis() as u64;
        self.timeouts = self
            .scenarios
            .iter()
            .flat_map(|scenario| &scenario.steps)
            .filter(|step| step.status == OutcomeStatus::Unconfirmed)
            .count() as u32;
        self.waiting_ms = self
            .scenarios
            .iter()
            .flat_map(|scenario| &scenario.steps)
            .map(|step| step.elapsed_ms)
            .sum();
        self.status = if self
            .scenarios
            .iter()
            .flat_map(|scenario| &scenario.steps)
            .any(|step| step.status == OutcomeStatus::Fail)
        {
            OutcomeStatus::Fail
        } else if self
            .scenarios
            .iter()
            .flat_map(|scenario| &scenario.steps)
            .any(|step| {
                matches!(
                    step.status,
                    OutcomeStatus::Unconfirmed | OutcomeStatus::Unknown | OutcomeStatus::NotTested
                )
            })
        {
            OutcomeStatus::Unknown
        } else if self
            .scenarios
            .iter()
            .any(|scenario| scenario.status == OutcomeStatus::Recovered)
            || self
                .scenarios
                .iter()
                .flat_map(|scenario| &scenario.steps)
                .any(|step| step.status == OutcomeStatus::Recovered)
        {
            OutcomeStatus::Recovered
        } else if self.scenarios.is_empty() {
            OutcomeStatus::NotTested
        } else {
            OutcomeStatus::Pass
        };
    }
}

pub fn write_results(run_dir: &std::path::Path, results: &Results) -> Result<(), String> {
    let text = serde_json::to_string_pretty(results).map_err(|error| error.to_string())?;
    crate::session::write_atomic(&run_dir.join("results.json"), text.as_bytes())?;
    let performance =
        serde_json::to_string_pretty(&results.performance).map_err(|error| error.to_string())?;
    crate::session::write_atomic(&run_dir.join("performance.json"), performance.as_bytes())
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
