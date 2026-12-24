use crate::report::{
    aggregate_status, write_results, OutcomeStatus, ResultCategory, Results, ScenarioResult, StepResult,
};
use crate::scenario::{
    Action, CaptureRequest, Scenario, ScenarioControl, ScenarioFile, Step, StepEvidence,
    StepFailure,
};
use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

pub fn run(
    file: &ScenarioFile,
    run_id: String,
    run_dir: &Path,
    control: &mut dyn ScenarioControl,
) -> Result<Results, String> {
    let expanded = crate::scenario::expand(file)?;
    let file = &expanded;
    crate::scenario::validate(file)?;
    let started = Instant::now();
    let mut results = Results::new(run_id.clone(), file.suite.clone(), control.performance());
    let mut captures: HashMap<(String, String, String), String> = HashMap::new();
    let mut recovered_next = false;
    for (scenario_index, scenario) in file.scenarios.iter().enumerate() {
        let scenario_started = Instant::now();
        let mut result = ScenarioResult {
            id: scenario.id.clone(),
            status: OutcomeStatus::NotTested,
            elapsed_ms: 0,
            steps: Vec::new(),
            diagnostic: None,
        };
        if recovered_next {
            result.steps.push(StepResult {
                id: "__recovery".into(),
                action: "recovery".into(),
                expected: "независимый сценарий восстановлен после предыдущего FAIL".into(),
                status: OutcomeStatus::Recovered,
                required: true,
                category: ResultCategory::None,
                actual: "recovery confirmed".into(),
                elapsed_ms: 0,
                identities: Default::default(),
                diagnostic: None,
                screenshots: Vec::new(),
                visual_assertions: Vec::new(),
            });
            recovered_next = false;
        }
        let ready_timeout = scenario
            .steps
            .first()
            .map(|step| Duration::from_millis(step.timeout_ms))
            .unwrap_or(Duration::from_secs(20));
        let ready = control.wait_ready(ready_timeout);
        if let Err(failure) = ready {
            result.status = failure.status;
            result.diagnostic = Some(format!("wait_ready: {}", failure.diagnostic));
            let mut step = synthetic_step("__ready", "wait_ready", failure);
            if let Some(package) = attach_failure_diagnostics(
                control,
                &run_id,
                &scenario.id,
                run_dir,
                &mut step,
            ) {
                results.diagnostic_packages.push(package);
            }
            result.steps.push(step);
        } else {
            for step in &scenario.steps {
                let step_result = execute_step(
                    file,
                    scenario,
                    step,
                    &run_id,
                    run_dir,
                    control,
                    &mut captures,
                );
                let failed = step_result.status.prevents_success()
                    && step_result.status != OutcomeStatus::Skip;
                if let Some(milliseconds) = step_result
                    .identities
                    .get("capture_total_ms")
                    .and_then(|value| value.parse::<u64>().ok())
                {
                    results.performance.capture_ms = Some(milliseconds);
                }
                let diff_ms: u64 = step_result
                    .identities
                    .iter()
                    .filter(|(key, _)| key.ends_with(":visual_diff_ms"))
                    .filter_map(|(_, value)| value.parse::<u64>().ok())
                    .sum();
                if diff_ms > 0 {
                    results.performance.visual_diff_ms = Some(diff_ms);
                }
                if let Some(package) = step_result.identities.get("diagnostic_package") {
                    results.diagnostic_packages.push(package.clone());
                }
                result.steps.push(step_result);
                result.status = scenario_status(&result.steps);
                result.elapsed_ms = scenario_started.elapsed().as_millis() as u64;
                results.scenarios.push(result.clone());
                let _ = write_results(run_dir, &results);
                results.scenarios.pop();
                if failed {
                    result.diagnostic =
                        Some(format!("остановлен на шаге {step:?}", step = step.id));
                    break;
                }
            }
        }
        result.status = scenario_status(&result.steps);
        result.elapsed_ms = scenario_started.elapsed().as_millis() as u64;
        results.scenarios.push(result.clone());
        let _ = write_results(run_dir, &results);
        let failed = result.status.prevents_success();
        if failed && file.continue_on_error && scenario_index + 1 < file.scenarios.len() {
            match control.recover(Duration::from_secs(20)) {
                Ok(_) => recovered_next = true,
                Err(failure) => {
                    for remaining in file.scenarios.iter().skip(scenario_index + 1) {
                        results.scenarios.push(ScenarioResult {
                            id: remaining.id.clone(),
                            status: OutcomeStatus::NotTested,
                            elapsed_ms: 0,
                            steps: vec![synthetic_step(
                                "__recovery",
                                "recovery",
                                StepFailure {
                                    status: OutcomeStatus::NotTested,
                                    diagnostic: format!(
                                        "recovery после {} не подтверждён: {}",
                                        scenario.id, failure.diagnostic
                                    ),
                                    evidence: StepEvidence::default(),
                                    assessments: Vec::new(),
                                },
                            )],
                            diagnostic: Some("recovery не подтверждён".into()),
                        });
                    }
                    break;
                }
            }
        }
        if failed && !file.continue_on_error {
            for remaining in file.scenarios.iter().skip(scenario_index + 1) {
                results.scenarios.push(ScenarioResult {
                    id: remaining.id.clone(),
                    status: OutcomeStatus::NotTested,
                    elapsed_ms: 0,
                    steps: Vec::new(),
                    diagnostic: Some("предыдущий обязательный сценарий не прошёл".into()),
                });
            }
            break;
        }
    }
    results.performance = control.performance();
    results.finish(started);
    write_results(run_dir, &results)?;
    write_summary(run_dir, &results)?;
    Ok(results)
}

fn execute_step(
    file: &ScenarioFile,
    scenario: &Scenario,
    step: &Step,
    run_id: &str,
    run_dir: &Path,
    control: &mut dyn ScenarioControl,
    captures: &mut HashMap<(String, String, String), String>,
) -> StepResult {
    let started = Instant::now();
    let timeout = Duration::from_millis(step.timeout_ms);
    let expected = if step.expect.is_empty() {
        format!(
            "{} завершён с подтверждённым результатом",
            step.action.name()
        )
    } else {
        step.expect.clone()
    };
    let mut assessments = Vec::new();
    let outcome = match &step.action {
        Action::WaitReady => control.wait_ready(timeout),
        Action::Capture {
            name,
            participant,
            assertion,
        } => 'capture: {
            let expect_released = assertion
                .as_ref()
                .is_some_and(|assertion| assertion.expect_released);
            let expectations = match control.capture_expectations(participant.as_deref(), expect_released) {
                Ok(expectations) => expectations,
                Err(failure) => break 'capture Err(failure),
            };
            let mut assertion = assertion.clone();
            if let Some(spec) = assertion.as_mut() {
                if let Some(compare_step) = &spec.compare_step {
                    let participant = participant.clone().unwrap_or_else(|| "layout".into());
                    let key = (scenario.id.clone(), compare_step.clone(), participant);
                    let reference = captures.get(&key).or_else(|| {
                        captures
                            .iter()
                            .find(|((scenario_id, step_id, _), _)| {
                                scenario_id == &scenario.id && step_id == compare_step
                            })
                            .map(|(_, path)| path)
                    });
                    match reference {
                        Some(path) => {
                            spec.reference = Some(run_dir.join(path));
                            spec.reference_is_capture = true;
                        }
                        None => {
                            let failure = StepFailure::fail(format!(
                                "compare_step {compare_step} не имеет capture"
                            ));
                            break 'capture Err(failure);
                        }
                    }
                }
            }
            let request = CaptureRequest {
                run_dir: run_dir.to_path_buf(),
                run_id: run_id.into(),
                scenario_id: scenario.id.clone(),
                step_id: step.id.clone(),
                name: name.clone(),
                participant: participant.clone(),
                assertion,
                expect_released,
                expectations,
            };
            let capture_started = Instant::now();
            let deadline = capture_started + timeout;
            let mut last: Option<StepFailure> = None;
            let mut capture_attempts = 0u32;
            let mut automatic_retries = 0u32;
            loop {
                match crate::capture::capture(&request) {
                    Ok(outcome) => {
                        let mut evidence = outcome.evidence;
                        if let Some(path) = evidence.screenshots.first() {
                            let participant =
                                participant.clone().unwrap_or_else(|| "layout".into());
                            captures.insert(
                                (scenario.id.clone(), step.id.clone(), participant),
                                path.clone(),
                            );
                        }
                        if let Some(previous) = last.as_ref() {
                            evidence
                                .identities
                                .insert("recovered".into(), "true".into());
                            evidence.identities.insert(
                                "recovered_from".into(),
                                previous.diagnostic.clone(),
                            );
                            evidence.identities.insert(
                                "capture_attempts".into(),
                                capture_attempts.saturating_add(1).to_string(),
                            );
                            if let Some(frames) = previous.evidence.identities.get("recovery_frames") {
                                evidence
                                    .identities
                                    .insert("recovery_frames".into(), frames.clone());
                            }
                        }
                        if automatic_retries > 0 {
                            evidence.identities.insert(
                                "automatic_retries".into(),
                                automatic_retries.to_string(),
                            );
                        }
                        assessments.extend(outcome.assessments);
                        break Ok(evidence);
                    }
                    Err(mut failure) => {
                        capture_attempts = capture_attempts.saturating_add(1);
                        let preserved = preserve_failure_frames(run_dir, &failure.evidence, capture_attempts);
                        if !preserved.is_empty() {
                            failure.evidence.identities.insert(
                                "recovery_frames".into(),
                                preserved.join(";"),
                            );
                        }
                        let terminal = failure.assessments.iter().any(|assessment| {
                            matches!(
                                assessment.code.as_str(),
                                "reference_unavailable"
                                    | "reference_missing"
                                    | "capture_dimensions_mismatch"
                            )
                        });
                        assessments = failure.assessments.clone();
                        let external = failure.diagnostic.contains("CaptureUnavailable(offender)");
                        last = Some(failure);
                        let deadline = if external {
                            capture_started + timeout.min(Duration::from_secs(1))
                        } else {
                            deadline
                        };
                        if terminal || Instant::now() >= deadline {
                            let mut failure = last.expect("capture failure");
                            if automatic_retries > 0 {
                                failure.evidence.identities.insert(
                                    "automatic_retries".into(),
                                    automatic_retries.to_string(),
                                );
                            }
                            break Err(failure);
                        }
                        automatic_retries = automatic_retries.saturating_add(1);
                        std::thread::sleep(Duration::from_millis(100));
                    }
                }
            }
        }
        Action::Flicker {
            participant,
            duration_ms,
            interval_ms,
            assertion,
        } => execute_flicker(
            scenario,
            step,
            run_id,
            run_dir,
            control,
            participant,
            *duration_ms,
            *interval_ms,
            assertion,
            timeout,
        ),
        action => control.execute(action, timeout),
    };
    let mut result = step_result(step, expected, started, outcome, assessments);
    if result.status.prevents_success() || result.status == OutcomeStatus::Recovered {
        let _ = attach_failure_diagnostics(control, run_id, &scenario.id, run_dir, &mut result);
    }
    if !step.required && result.status.prevents_success() {
        result.status = OutcomeStatus::Skip;
    }
    let _ = file;
    result
}

fn attach_failure_diagnostics(
    control: &mut dyn ScenarioControl,
    run_id: &str,
    scenario_id: &str,
    run_dir: &Path,
    result: &mut StepResult,
) -> Option<String> {
    let context = crate::scenario::DiagnosticContext {
        run_id: run_id.into(),
        scenario_id: scenario_id.into(),
        step_id: result.id.clone(),
        expected: result.expected.clone(),
        actual: result.actual.clone(),
        elapsed_ms: result.elapsed_ms,
    };
    let mut diagnostic = control.diagnostics(&context).unwrap_or_else(|error| {
        serde_json::json!({
            "run_id": context.run_id,
            "scenario_id": context.scenario_id,
            "step_id": context.step_id,
            "expected": context.expected,
            "actual": context.actual,
            "elapsed_ms": context.elapsed_ms,
            "collection_error": error,
        })
    });
    let path = run_dir
        .join("diagnostics")
        .join(safe_component(scenario_id))
        .join(format!("{}.json", safe_component(&result.id)));
    match serde_json::to_string_pretty(&diagnostic)
        .map_err(|error| error.to_string())
        .and_then(|text| crate::session::write_atomic(&path, text.as_bytes()))
    {
        Ok(()) => {
            if let Ok(relative) = path.strip_prefix(run_dir) {
                result.identities.insert(
                    "diagnostic_package".into(),
                    relative.to_string_lossy().replace('\\', "/"),
                );
            }
        }
        Err(error) => {
            result.identities.insert("diagnostic_write_error".into(), error);
        }
    }
    let request = CaptureRequest {
        run_dir: run_dir.to_path_buf(),
        run_id: run_id.into(),
        scenario_id: scenario_id.into(),
        step_id: result.id.clone(),
        name: "failure".into(),
        participant: None,
        assertion: None,
        expect_released: false,
        expectations: Default::default(),
    };
    match capture_diagnostic_bounded(request) {
        Ok(outcome) => result.screenshots.extend(outcome.evidence.screenshots),
        Err(failure) => {
            result.identities.insert("diagnostic_capture_error".into(), failure.diagnostic);
        }
    }
    if let Some(error) = result.identities.get("diagnostic_capture_error") {
        if let Some(object) = diagnostic.as_object_mut() {
            object.insert("capture_error".into(), error.clone().into());
            if let Ok(text) = serde_json::to_string_pretty(&diagnostic) {
                let _ = crate::session::write_atomic(&path, text.as_bytes());
            }
        }
    }
    result.identities.get("diagnostic_package").cloned()
}

fn execute_flicker(
    scenario: &Scenario,
    step: &Step,
    run_id: &str,
    run_dir: &Path,
    control: &mut dyn ScenarioControl,
    participant: &str,
    duration_ms: u64,
    interval_ms: u64,
    assertion: &crate::visual_assertions::VisualSpec,
    timeout: Duration,
) -> Result<StepEvidence, StepFailure> {
    let started = Instant::now();
    let deadline = started + timeout.min(Duration::from_millis(duration_ms));
    let expectations = control.capture_expectations(Some(participant), false)?;
    let mut samples = 0u32;
    let mut intervals = Vec::new();
    let mut previous = None;
    let mut first_capture = None;
    let mut first_screenshot = None;
    let mut last_screenshot = None;
    let mut result = (|| {
        loop {
            let sample_started = Instant::now();
            if let Some(previous) = previous {
                intervals.push(sample_started.duration_since(previous).as_millis() as u64);
            }
            previous = Some(sample_started);
            let mut spec = assertion.clone();
            if let Some(reference) = &first_capture {
                spec.kind = crate::visual_assertions::VisualKind::Same;
                spec.reference = Some(run_dir.join(reference));
                spec.reference_is_capture = true;
                spec.compare_step = None;
            }
            let request = CaptureRequest {
                run_dir: run_dir.to_path_buf(),
                run_id: run_id.into(),
                scenario_id: scenario.id.clone(),
                step_id: step.id.clone(),
                name: format!("flicker-{samples:02}"),
                participant: Some(participant.into()),
                assertion: Some(spec),
                expect_released: false,
                expectations: expectations.clone(),
            };
            let outcome = crate::capture::capture(&request)?;
            samples = samples.saturating_add(1);
            if first_capture.is_none() {
                first_capture = outcome.evidence.screenshots.first().cloned();
                first_screenshot = outcome.evidence.screenshots.first().cloned();
            }
            last_screenshot = outcome.evidence.screenshots.first().cloned();
            if sample_started >= deadline {
                break;
            }
            std::thread::sleep(
                Duration::from_millis(interval_ms)
                    .min(deadline.saturating_duration_since(Instant::now())),
            );
            if Instant::now() >= deadline {
                break;
            }
        }
        if samples < 2 {
            return Err(StepFailure::unconfirmed(
                "flicker sampling не получил два кадра в ограниченном interval",
            ));
        }
        let actual_duration = started.elapsed().as_millis() as u64;
        let maximum_interval = intervals.iter().copied().max();
        let mean = (!intervals.is_empty()).then(|| {
            intervals.iter().sum::<u64>() as f64 / intervals.len() as f64
        });
        let mut evidence = StepEvidence {
            actual: format!(
                "flicker samples={samples} duration_ms={actual_duration} max_interval_ms={maximum_interval:?}"
            ),
            ..Default::default()
        };
        if let Some(path) = &first_screenshot {
            evidence.screenshots.push(path.clone());
        }
        if let Some(path) = &last_screenshot {
            if Some(path) != first_screenshot.as_ref() {
                evidence.screenshots.push(path.clone());
            }
        }
        evidence
            .identities
            .insert("sample_count".into(), samples.to_string());
        evidence.identities.insert(
            "minimum_detectable_ms".into(),
            maximum_interval.map_or_else(|| "Unknown".into(), |value| value.to_string()),
        );
        if let Some(mean) = mean {
            evidence
                .identities
                .insert("mean_interval_ms".into(), format!("{mean:.3}"));
        }
        Ok(evidence)
    })();
    if let Err(failure) = &mut result {
        failure.evidence.identities.insert(
            "sample_count".into(),
            samples.to_string(),
        );
    }
    let actual_duration = started.elapsed().as_millis() as u64;
    let maximum_interval = intervals.iter().copied().max();
    control.record_flicker(crate::report::FlickerReport {
        step_id: step.id.clone(),
        requested_duration_ms: duration_ms,
        actual_duration_ms: actual_duration,
        sample_count: samples,
        mean_interval_ms: (!intervals.is_empty()).then(|| {
            intervals.iter().sum::<u64>() as f64 / intervals.len() as f64
        }),
        minimum_detectable_ms: maximum_interval,
    });
    result
}

fn step_result(
    step: &Step,
    expected: String,
    started: Instant,
    outcome: Result<StepEvidence, StepFailure>,
    mut assessments: Vec<crate::visual_assertions::VisualAssessment>,
) -> StepResult {
    let elapsed_ms = started.elapsed().as_millis() as u64;
    match outcome {
        Ok(evidence) => {
            let recovered = evidence
                .identities
                .get("recovered")
                .is_some_and(|value| value == "true");
            let recovered_from = evidence
                .identities
                .get("recovered_from")
                .cloned();
            StepResult {
                id: step.id.clone(),
                action: step.action.name().into(),
                expected,
                status: if recovered {
                    OutcomeStatus::Recovered
                } else {
                    OutcomeStatus::Pass
                },
                required: step.required,
                category: if recovered {
                    ResultCategory::RecoveredViolation
                } else {
                    ResultCategory::None
                },
                actual: evidence.actual,
                elapsed_ms,
                identities: evidence.identities,
                diagnostic: recovered_from,
                screenshots: evidence.screenshots,
                visual_assertions: assessments,
            }
        }
        Err(failure) => {
            assessments.extend(failure.assessments);
            let category = ResultCategory::from_failure(failure.status, &failure.diagnostic);
            StepResult {
                id: step.id.clone(),
                action: step.action.name().into(),
                expected,
                status: failure.status,
                required: step.required,
                category,
                actual: failure.evidence.actual,
                elapsed_ms,
                identities: failure.evidence.identities,
                diagnostic: Some(failure.diagnostic),
                screenshots: failure.evidence.screenshots,
                visual_assertions: assessments,
            }
        }
    }
}

fn synthetic_step(id: &str, action: &str, failure: StepFailure) -> StepResult {
    StepResult {
        id: id.into(),
        action: action.into(),
        expected: action.into(),
        status: failure.status,
        required: true,
        category: ResultCategory::from_failure(failure.status, &failure.diagnostic),
        actual: failure.evidence.actual,
        elapsed_ms: 0,
        identities: failure.evidence.identities,
        diagnostic: Some(failure.diagnostic),
        screenshots: failure.evidence.screenshots,
        visual_assertions: failure.assessments,
    }
}

fn scenario_status(steps: &[StepResult]) -> OutcomeStatus {
    aggregate_status(
        &steps
            .iter()
            .map(|step| step.status)
            .collect::<Vec<_>>(),
    )
}

fn preserve_failure_frames(
    run_dir: &Path,
    evidence: &StepEvidence,
    attempt: u32,
) -> Vec<String> {
    let mut preserved = Vec::new();
    for screenshot in &evidence.screenshots {
        let source = run_dir.join(screenshot);
        let Some(stem) = source.file_stem().and_then(|value| value.to_str()) else {
            continue;
        };
        let destination = source.with_file_name(format!("{stem}-attempt-{attempt:03}.png"));
        if std::fs::copy(&source, &destination).is_err() {
            continue;
        }
        let metadata = source.with_extension("json");
        if metadata.is_file() {
            let _ = std::fs::copy(&metadata, destination.with_extension("json"));
        }
        if let Ok(relative) = destination.strip_prefix(run_dir) {
            preserved.push(relative.to_string_lossy().replace('\\', "/"));
        }
    }
    preserved
}

fn capture_diagnostic_bounded(
    request: CaptureRequest,
) -> Result<crate::scenario::CaptureOutcome, StepFailure> {
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("visual-lab-failure-capture".into())
        .spawn(move || {
            let _ = tx.try_send(crate::capture::capture(&request));
        })
        .map_err(|error| StepFailure::unknown(format!("diagnostic capture spawn: {error}")))?;
    rx.recv_timeout(Duration::from_secs(2)).map_err(|error| {
        StepFailure::unknown(format!("diagnostic capture deadline 2000 ms: {error}"))
    })?
}

fn safe_component(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '-' | '_') {
                character
            } else {
                '_'
            }
        })
        .take(96)
        .collect()
}

fn write_summary(run_dir: &Path, results: &Results) -> Result<(), String> {
    let mut text = format!("# Visual Lab {} — {:?}\n\n", results.suite, results.status);
    text.push_str(&format!(
        "run_id: `{}`; elapsed_ms: {}; process_restarts: {}; intentional_duplicate_starts: {}; automatic_retries: {}; repeated_actions (total): {}; timeouts: {}.\n\n",
        results.run_id,
        results.elapsed_ms,
        results.process_restarts,
        results.intentional_duplicate_starts,
        results
            .automatic_retries
            .map_or_else(|| "unavailable".into(), |value| value.to_string()),
        results.repeated_actions,
        results.timeouts
    ));
    text.push_str(&format!(
        "counts: PASS={} FAIL={} RECOVERED={} UNCONFIRMED={} UNKNOWN={} SKIP={} NOT_TESTED={}.\n",
        results.counts.pass,
        results.counts.fail,
        results.counts.recovered,
        results.counts.unconfirmed,
        results.counts.unknown,
        results.counts.skip,
        results.counts.not_tested,
    ));
    text.push_str(&format!(
        "categories: production={} infrastructure={} external={} unconfirmed={} recovered={} required_not_tested={}.\n\n",
        results.issues.production,
        results.issues.test_infrastructure,
        results.issues.external_interference,
        results.issues.unconfirmed_operations,
        results.issues.recovered,
        results.issues.required_not_tested,
    ));
    text.push_str(
        "| Scenario | Step | Status | elapsed_ms | Diagnostic |\n|---|---|---|---:|---|\n",
    );
    for scenario in &results.scenarios {
        if scenario.steps.is_empty() {
            text.push_str(&format!(
                "| {} | — | {:?} | 0 | {} |\n",
                scenario.id,
                scenario.status,
                scenario.diagnostic.clone().unwrap_or_default()
            ));
        }
        for step in &scenario.steps {
            text.push_str(&format!(
                "| {} | {} | {:?} | {} | {} |\n",
                scenario.id,
                step.id,
                step.status,
                step.elapsed_ms,
                step.diagnostic
                    .clone()
                    .unwrap_or_default()
                    .replace('|', "\\|")
                    .replace('\n', " "),
            ));
        }
    }
    crate::session::write_atomic(&run_dir.join("summary.md"), text.as_bytes())
}

pub fn scenario_file(path: &Path) -> Result<ScenarioFile, String> {
    crate::scenario::load(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::PerformanceReport;

    struct FailedReady;

    impl ScenarioControl for FailedReady {
        fn wait_ready(&mut self, _timeout: Duration) -> Result<StepEvidence, StepFailure> {
            Err(StepFailure::unconfirmed("frontend readiness timeout"))
        }

        fn execute(&mut self, _action: &Action, _timeout: Duration) -> Result<StepEvidence, StepFailure> {
            unreachable!("failed wait_ready не выполняет шаги")
        }

        fn recover(&mut self, _timeout: Duration) -> Result<StepEvidence, StepFailure> {
            unreachable!("continue_on_error отключён")
        }

        fn capture_expectations(
            &mut self,
            _participant: Option<&str>,
            _expect_released: bool,
        ) -> Result<std::collections::BTreeMap<String, crate::scenario::RenderExpectation>, StepFailure> {
            Ok(Default::default())
        }

        fn diagnostics(&mut self, context: &crate::scenario::DiagnosticContext) -> Result<serde_json::Value, String> {
            Ok(serde_json::json!({
                "run_id": context.run_id,
                "scenario_id": context.scenario_id,
                "step_id": context.step_id,
                "expected": context.expected,
                "actual": context.actual,
            }))
        }

        fn record_flicker(&mut self, _report: crate::report::FlickerReport) {}

        fn performance(&self) -> PerformanceReport {
            PerformanceReport::default()
        }
    }

    #[test]
    fn wait_ready_failure_retains_bounded_diagnostic_package() {
        let root = std::env::temp_dir().join(format!(
            "presentator-ready-diagnostics-{}-{}",
            std::process::id(),
            crate::report::now_ms()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let input = ScenarioFile {
            schema: 1,
            suite: "ready-test".into(),
            continue_on_error: false,
            scenarios: vec![Scenario {
                id: "startup".into(),
                steps: vec![Step {
                    id: "ready".into(),
                    timeout_ms: 50,
                    required: true,
                    expect: String::new(),
                    action: Action::WaitReady,
                }],
            }],
        };
        let results = run(&input, "ready-timeout".into(), &root, &mut FailedReady).unwrap();
        assert_eq!(results.status, OutcomeStatus::Unconfirmed);
        assert_eq!(results.diagnostic_packages.len(), 1);
        let package = root.join(&results.diagnostic_packages[0]);
        let text = std::fs::read_to_string(package).unwrap();
        assert!(text.contains("\"step_id\": \"__ready\""));
        assert!(text.contains("capture_error"));
        assert_eq!(results.counts.unconfirmed, 1);
        std::fs::remove_dir_all(root).unwrap();
    }
}
