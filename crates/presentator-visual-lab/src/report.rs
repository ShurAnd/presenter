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

    fn severity(self) -> u8 {
        match self {
            Self::Fail => 6,
            Self::Unconfirmed => 5,
            Self::Unknown => 4,
            Self::NotTested => 3,
            Self::Recovered => 2,
            Self::Pass => 1,
            Self::Skip => 0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResultCategory {
    #[default]
    None,
    Production,
    TestInfrastructure,
    ExternalInterference,
    UnconfirmedOperation,
    RecoveredViolation,
    NotTested,
}

impl ResultCategory {
    pub fn from_failure(status: OutcomeStatus, diagnostic: &str) -> Self {
        if diagnostic.contains("CaptureUnavailable(offender)")
            && ["hwnd=", "pid=", "class="]
                .iter()
                .all(|field| diagnostic.contains(field))
        {
            return Self::ExternalInterference;
        }
        match status {
            OutcomeStatus::Unconfirmed => Self::UnconfirmedOperation,
            OutcomeStatus::Unknown => Self::TestInfrastructure,
            OutcomeStatus::Fail
                if diagnostic.contains("missing_target")
                    || diagnostic.contains("empty_assertions")
                    || diagnostic.contains("empty_targets") =>
            {
                Self::TestInfrastructure
            }
            OutcomeStatus::Fail => Self::Production,
            OutcomeStatus::NotTested => Self::NotTested,
            OutcomeStatus::Recovered => Self::RecoveredViolation,
            OutcomeStatus::Pass | OutcomeStatus::Skip => Self::None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StepResult {
    pub id: String,
    pub action: String,
    pub expected: String,
    pub status: OutcomeStatus,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub category: ResultCategory,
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

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OperationMetrics {
    pub requested: u32,
    pub completed: u32,
    pub failed: u32,
    pub unconfirmed: u32,
    pub recovered: u32,
    pub timeouts: u32,
    pub samples_ms: Vec<u64>,
    pub p50_ms: Option<u64>,
    pub p95_ms: Option<u64>,
    pub max_ms: Option<u64>,
}

impl OperationMetrics {
    pub fn finish(&mut self) {
        self.samples_ms.sort_unstable();
        self.p50_ms = percentile(&self.samples_ms, 50);
        self.p95_ms = percentile(&self.samples_ms, 95);
        self.max_ms = self.samples_ms.last().copied();
    }
}

fn percentile(samples: &[u64], percentile: usize) -> Option<u64> {
    if samples.is_empty() {
        return None;
    }
    Some(samples[(samples.len() - 1) * percentile / 100])
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ProcessMetric {
    pub role: String,
    pub pid: u32,
    pub parent_pid: Option<u32>,
    pub attribution: String,
    pub cpu_seconds_total: Option<f64>,
    pub cpu_percent_one_core: Option<f64>,
    pub private_memory_bytes: Option<u64>,
    pub working_set_bytes: Option<u64>,
    pub hwnd_count: Option<usize>,
    pub handle_count: Option<u32>,
    pub thread_count: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub process_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creation_time_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gdi_object_count: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_object_count: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PreviewResourceSample {
    pub textures: usize,
    pub texture_bytes_accounted: u64,
    pub pending_delta_images: usize,
    pub pending_delta_bytes: u64,
    pub released_delta_images_total: u64,
    pub released_delta_bytes_total: u64,
    pub known_workers: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ResourceSample {
    pub checkpoint: String,
    pub timestamp_ms: u64,
    pub monotonic_elapsed_ms: u64,
    pub processes: Vec<ProcessMetric>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub lifecycles: BTreeMap<String, crate::session::LifecycleManifest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<PreviewResourceSample>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FlickerReport {
    pub step_id: String,
    pub requested_duration_ms: u64,
    pub actual_duration_ms: u64,
    pub sample_count: u32,
    pub mean_interval_ms: Option<f64>,
    pub minimum_detectable_ms: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StressReport {
    pub start: OperationMetrics,
    pub close: OperationMetrics,
    pub reset: OperationMetrics,
    pub repeated_commands: u32,
    pub reconnects: u32,
    pub process_restarts: u32,
    pub resources: Vec<ResourceSample>,
    pub flicker: Vec<FlickerReport>,
}

impl StressReport {
    pub fn record_start(&mut self, repeated: bool) {
        if repeated {
            self.repeated_commands = self.repeated_commands.saturating_add(1);
        }
    }

    pub fn finish(&mut self) {
        self.start.finish();
        self.close.finish();
        self.reset.finish();
    }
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
    #[serde(default)]
    pub stress: StressReport,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusCounts {
    #[serde(rename = "PASS")]
    pub pass: u32,
    #[serde(rename = "FAIL")]
    pub fail: u32,
    #[serde(rename = "RECOVERED")]
    pub recovered: u32,
    #[serde(rename = "UNCONFIRMED")]
    pub unconfirmed: u32,
    #[serde(rename = "UNKNOWN")]
    pub unknown: u32,
    #[serde(rename = "SKIP")]
    pub skip: u32,
    #[serde(rename = "NOT_TESTED")]
    pub not_tested: u32,
}

impl StatusCounts {
    fn add(&mut self, status: OutcomeStatus) {
        let value = match status {
            OutcomeStatus::Pass => &mut self.pass,
            OutcomeStatus::Fail => &mut self.fail,
            OutcomeStatus::Recovered => &mut self.recovered,
            OutcomeStatus::Unconfirmed => &mut self.unconfirmed,
            OutcomeStatus::Unknown => &mut self.unknown,
            OutcomeStatus::Skip => &mut self.skip,
            OutcomeStatus::NotTested => &mut self.not_tested,
        };
        *value = value.saturating_add(1);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueCounts {
    pub production: u32,
    pub test_infrastructure: u32,
    pub external_interference: u32,
    pub unconfirmed_operations: u32,
    pub recovered: u32,
    pub required_not_tested: u32,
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
    #[serde(default)]
    pub intentional_duplicate_starts: u32,
    #[serde(default)]
    pub automatic_retries: Option<u32>,
    pub repeated_actions: u32,
    pub timeouts: u32,
    pub waiting_ms: u64,
    #[serde(default)]
    pub counts: StatusCounts,
    #[serde(default)]
    pub issues: IssueCounts,
    #[serde(default)]
    pub diagnostic_packages: Vec<String>,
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
            intentional_duplicate_starts: 0,
            automatic_retries: Some(0),
            repeated_actions: 0,
            timeouts: 0,
            waiting_ms: 0,
            counts: StatusCounts::default(),
            issues: IssueCounts::default(),
            diagnostic_packages: Vec::new(),
            scenarios: Vec::new(),
            performance,
        }
    }

    pub fn finish(&mut self, started: std::time::Instant) {
        self.finished_at_ms = now_ms();
        self.elapsed_ms = started.elapsed().as_millis() as u64;
        let steps: Vec<_> = self
            .scenarios
            .iter()
            .flat_map(|scenario| &scenario.steps)
            .collect();
        self.process_restarts = self.performance.stress.process_restarts;
        self.intentional_duplicate_starts = self.performance.stress.repeated_commands;
        let automatic_retries = steps
            .iter()
            .filter_map(|step| step.identities.get("automatic_retries"))
            .filter_map(|value| value.parse::<u32>().ok())
            .fold(0u32, |total, value| total.saturating_add(value));
        self.automatic_retries = Some(automatic_retries);
        self.repeated_actions = self
            .intentional_duplicate_starts
            .saturating_add(automatic_retries);
        self.timeouts = steps
            .iter()
            .filter(|step| {
                step.diagnostic.as_deref().is_some_and(|diagnostic| {
                    let diagnostic = diagnostic.to_lowercase();
                    diagnostic.contains("timeout") || diagnostic.contains("таймаут")
                })
            })
            .count() as u32;
        self.waiting_ms = steps.iter().map(|step| step.elapsed_ms).sum();
        self.counts = StatusCounts::default();
        self.issues = IssueCounts::default();
        for step in steps {
            self.counts.add(step.status);
            match step.category {
                ResultCategory::Production if step.status == OutcomeStatus::Fail => {
                    self.issues.production = self.issues.production.saturating_add(1)
                }
                ResultCategory::TestInfrastructure
                    if matches!(step.status, OutcomeStatus::Fail | OutcomeStatus::Unknown) =>
                {
                    self.issues.test_infrastructure =
                        self.issues.test_infrastructure.saturating_add(1)
                }
                ResultCategory::ExternalInterference => {
                    self.issues.external_interference =
                        self.issues.external_interference.saturating_add(1)
                }
                ResultCategory::UnconfirmedOperation => {
                    self.issues.unconfirmed_operations =
                        self.issues.unconfirmed_operations.saturating_add(1)
                }
                ResultCategory::RecoveredViolation => {
                    self.issues.recovered = self.issues.recovered.saturating_add(1)
                }
                _ => {}
            }
            if step.required && step.status == OutcomeStatus::NotTested {
                self.issues.required_not_tested = self.issues.required_not_tested.saturating_add(1);
            }
        }
        self.status = aggregate_status(
            &self
                .scenarios
                .iter()
                .flat_map(|scenario| &scenario.steps)
                .map(|step| step.status)
                .collect::<Vec<_>>(),
        );
    }
}

pub fn aggregate_status(steps: &[OutcomeStatus]) -> OutcomeStatus {
    steps
        .iter()
        .copied()
        .max_by_key(|status| status.severity())
        .unwrap_or(OutcomeStatus::NotTested)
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

#[cfg(test)]
mod tests {
    use super::*;

    fn metric_step(
        id: &str,
        status: OutcomeStatus,
        diagnostic: Option<&str>,
        automatic_retries: Option<u32>,
    ) -> StepResult {
        StepResult {
            id: id.into(),
            action: "capture".into(),
            expected: "capture".into(),
            status,
            required: true,
            category: ResultCategory::None,
            actual: String::new(),
            elapsed_ms: 0,
            identities: automatic_retries
                .map(|value| ("automatic_retries".into(), value.to_string()))
                .into_iter()
                .collect(),
            diagnostic: diagnostic.map(str::to_string),
            screenshots: Vec::new(),
            visual_assertions: Vec::new(),
        }
    }

    fn with_step(results: &mut Results, step: StepResult) {
        results.scenarios.push(ScenarioResult {
            id: "metrics".into(),
            status: step.status,
            elapsed_ms: 0,
            steps: vec![step],
            diagnostic: None,
        });
    }

    #[test]
    fn s01_regular_start_is_not_an_intentional_duplicate() {
        let mut stress = StressReport::default();
        stress.record_start(false);
        assert_eq!(stress.repeated_commands, 0);
    }

    #[test]
    fn s02_intentional_duplicate_start_is_counted_separately() {
        let mut stress = StressReport::default();
        stress.record_start(true);
        assert_eq!(stress.repeated_commands, 1);
    }

    #[test]
    fn s03_observed_automatic_capture_retries_are_aggregated() {
        let mut results = Results::new("run".into(), "metrics".into(), PerformanceReport::default());
        with_step(
            &mut results,
            metric_step("retry", OutcomeStatus::Recovered, None, Some(2)),
        );
        results.finish(std::time::Instant::now());
        assert_eq!(results.automatic_retries, Some(2));
        assert_eq!(results.intentional_duplicate_starts, 0);
        assert_eq!(results.repeated_actions, 2);
    }

    #[test]
    fn s04_metric_categories_and_json_are_consistent() {
        let mut performance = PerformanceReport::default();
        performance.stress.record_start(false);
        performance.stress.record_start(true);
        performance.stress.process_restarts = 1;
        let mut results = Results::new("run".into(), "metrics".into(), performance);
        with_step(
            &mut results,
            metric_step("retry", OutcomeStatus::Recovered, Some("capture timeout"), Some(1)),
        );
        results.finish(std::time::Instant::now());
        assert_eq!(results.intentional_duplicate_starts, 1);
        assert_eq!(results.automatic_retries, Some(1));
        assert_eq!(results.process_restarts, 1);
        assert_eq!(results.repeated_actions, 2);
        assert_eq!(results.timeouts, 1);
        let json = serde_json::to_value(results).unwrap();
        assert_eq!(json["intentional_duplicate_starts"], 1);
        assert_eq!(json["automatic_retries"], 1);
        assert_eq!(json["process_restarts"], 1);
        assert_eq!(json["repeated_actions"], 2);
        assert_eq!(json["timeouts"], 1);
    }

    #[test]
    fn s05_zero_measurement_is_distinct_from_unavailable_legacy_data() {
        let results = Results::new("run".into(), "metrics".into(), PerformanceReport::default());
        assert_eq!(results.automatic_retries, Some(0));
        let mut json = serde_json::to_value(results).unwrap();
        assert_eq!(json["automatic_retries"], 0);
        json.as_object_mut().unwrap().remove("automatic_retries");
        json.as_object_mut()
            .unwrap()
            .remove("intentional_duplicate_starts");
        let legacy: Results = serde_json::from_value(json).unwrap();
        assert_eq!(legacy.automatic_retries, None);
    }

    #[test]
    fn unconfirmed_is_not_hidden_by_unknown_and_all_counts_survive() {
        let performance = PerformanceReport::default();
        let mut results = Results::new("run".into(), "full".into(), performance);
        for (status, category) in [
            (OutcomeStatus::Unknown, ResultCategory::ExternalInterference),
            (OutcomeStatus::Unconfirmed, ResultCategory::UnconfirmedOperation),
            (OutcomeStatus::Recovered, ResultCategory::RecoveredViolation),
            (OutcomeStatus::Pass, ResultCategory::None),
            (OutcomeStatus::Skip, ResultCategory::None),
        ] {
            results.scenarios.push(ScenarioResult {
                id: status.to_string(),
                status,
                elapsed_ms: 0,
                steps: vec![StepResult {
                    id: "step".into(),
                    action: "test".into(),
                    expected: "test".into(),
                    status,
                    required: true,
                    category,
                    actual: String::new(),
                    elapsed_ms: 0,
                    identities: BTreeMap::new(),
                    diagnostic: None,
                    screenshots: Vec::new(),
                    visual_assertions: Vec::new(),
                }],
                diagnostic: None,
            });
        }
        results.finish(std::time::Instant::now());
        assert_eq!(results.status, OutcomeStatus::Unconfirmed);
        assert_eq!(results.counts.pass, 1);
        assert_eq!(results.counts.skip, 1);
        assert_eq!(results.counts.recovered, 1);
        assert_eq!(results.counts.unconfirmed, 1);
        assert_eq!(results.counts.unknown, 1);
        assert_eq!(results.issues.external_interference, 1);
        assert_eq!(results.issues.unconfirmed_operations, 1);
        assert_eq!(results.issues.recovered, 1);
    }

    #[test]
    fn capture_without_hwnd_pid_class_is_not_external_interference() {
        assert_eq!(
            ResultCategory::from_failure(
                OutcomeStatus::Unknown,
                "CaptureUnavailable(offender): [window hidden or minimized]",
            ),
            ResultCategory::TestInfrastructure
        );
    }

    #[test]
    fn q33_recovered_remains_distinct_after_initial_violation() {
        assert_eq!(
            aggregate_status(&[OutcomeStatus::Fail, OutcomeStatus::Recovered]),
            OutcomeStatus::Fail
        );
        assert_eq!(
            aggregate_status(&[OutcomeStatus::Recovered, OutcomeStatus::Pass]),
            OutcomeStatus::Recovered
        );
        assert!(!OutcomeStatus::Recovered.prevents_success());
    }

    #[test]
    fn required_not_tested_and_fail_have_explicit_priority() {
        assert_eq!(
            aggregate_status(&[OutcomeStatus::Unknown, OutcomeStatus::NotTested]),
            OutcomeStatus::Unknown
        );
        assert_eq!(
            aggregate_status(&[OutcomeStatus::Unconfirmed, OutcomeStatus::Fail]),
            OutcomeStatus::Fail
        );
        assert_eq!(aggregate_status(&[]), OutcomeStatus::NotTested);
    }
}

impl std::fmt::Display for OutcomeStatus {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{self:?}")
    }
}
