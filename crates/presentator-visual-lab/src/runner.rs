use crate::report::{write_results, OutcomeStatus, Results, ScenarioResult, StepResult};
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
            result
                .steps
                .push(synthetic_step("__ready", "wait_ready", failure));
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
        } => {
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
                            return step_result(step, expected, started, Err(failure), Vec::new());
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
            };
            let deadline = Instant::now() + timeout;
            let mut last: Option<StepFailure> = None;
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
                        if last.is_some() {
                            evidence
                                .identities
                                .insert("recovered".into(), "true".into());
                        }
                        assessments.extend(outcome.assessments);
                        break Ok(evidence);
                    }
                    Err(failure) => {
                        let terminal = failure.assessments.iter().any(|assessment| {
                            matches!(
                                assessment.code.as_str(),
                                "reference_unavailable"
                                    | "reference_missing"
                                    | "capture_dimensions_mismatch"
                            )
                        });
                        assessments = failure.assessments.clone();
                        last = Some(failure);
                        if terminal || Instant::now() >= deadline {
                            break Err(last.expect("capture failure"));
                        }
                        std::thread::sleep(Duration::from_millis(100));
                    }
                }
            }
        }
        action => control.execute(action, timeout),
    };
    let mut result = step_result(step, expected, started, outcome, assessments);
    if result.status.prevents_success() {
        let request = CaptureRequest {
            run_dir: run_dir.to_path_buf(),
            run_id: run_id.into(),
            scenario_id: scenario.id.clone(),
            step_id: step.id.clone(),
            name: "failure".into(),
            participant: None,
            assertion: None,
        };
        if let Ok(outcome) = crate::capture::capture(&request) {
            result.screenshots.extend(outcome.evidence.screenshots);
        }
    }
    if !step.required && result.status.prevents_success() {
        result.status = OutcomeStatus::Skip;
    }
    let _ = file;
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
            StepResult {
                id: step.id.clone(),
                action: step.action.name().into(),
                expected,
                status: if recovered {
                    OutcomeStatus::Recovered
                } else {
                    OutcomeStatus::Pass
                },
                actual: evidence.actual,
                elapsed_ms,
                identities: evidence.identities,
                diagnostic: None,
                screenshots: evidence.screenshots,
                visual_assertions: assessments,
            }
        }
        Err(failure) => {
            assessments.extend(failure.assessments);
            StepResult {
                id: step.id.clone(),
                action: step.action.name().into(),
                expected,
                status: failure.status,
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
        actual: failure.evidence.actual,
        elapsed_ms: 0,
        identities: failure.evidence.identities,
        diagnostic: Some(failure.diagnostic),
        screenshots: failure.evidence.screenshots,
        visual_assertions: failure.assessments,
    }
}

fn scenario_status(steps: &[StepResult]) -> OutcomeStatus {
    if steps.is_empty() {
        return OutcomeStatus::NotTested;
    }
    if steps.iter().any(|step| step.status == OutcomeStatus::Fail) {
        OutcomeStatus::Fail
    } else if steps.iter().any(|step| {
        matches!(
            step.status,
            OutcomeStatus::Unconfirmed | OutcomeStatus::Unknown | OutcomeStatus::NotTested
        )
    }) {
        OutcomeStatus::Unknown
    } else if steps
        .iter()
        .any(|step| step.status == OutcomeStatus::Recovered)
    {
        OutcomeStatus::Recovered
    } else {
        OutcomeStatus::Pass
    }
}

fn write_summary(run_dir: &Path, results: &Results) -> Result<(), String> {
    let mut text = format!("# Visual Lab {} — {:?}\n\n", results.suite, results.status);
    text.push_str(&format!(
        "run_id: `{}`; elapsed_ms: {}; restarts: {}; repeated_actions: {}; timeouts: {}.\n\n",
        results.run_id,
        results.elapsed_ms,
        results.process_restarts,
        results.repeated_actions,
        results.timeouts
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
