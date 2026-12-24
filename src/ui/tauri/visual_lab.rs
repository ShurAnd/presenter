use super::lifecycle::{embedded_submit, embedded_wait};
use super::shell::ShellState;
use presentator_api::commands::{FleetStartInput, MaterialFileInput, SyncLimits, VideoControlDto};
use presentator_api::{
    ApplicationApi, ApplicationSnapshotDto, MaterialId, PlaybackPhaseDto, PreparationStatusDto,
    UserCommand,
};
use presentator_visual_lab::scenario::{
    Action, DiagnosticContext, RenderExpectation, ScenarioControl, StepEvidence, StepFailure,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(super) fn run_scenario(
    shell: &Arc<ShellState>,
    _app: &tauri::AppHandle,
) -> Result<String, String> {
    let run_dir = presentator_visual_lab::run_dir()
        .ok_or_else(|| "Visual Lab run directory unavailable".to_string())?;
    let layout = presentator_visual_lab::layout()
        .ok_or_else(|| "Visual Lab layout unavailable".to_string())?;
    let scenario_path = std::env::var_os("PRESENTATOR_VISUAL_LAB_SCENARIO")
        .map(PathBuf::from)
        .ok_or_else(|| "PRESENTATOR_VISUAL_LAB_SCENARIO не задан".to_string())?;
    let mut file = presentator_visual_lab::runner::scenario_file(&scenario_path)?;
    file = presentator_visual_lab::scenario::expand(&file)?;
    let repository_root = scenario_path
        .canonicalize()
        .map_err(|error| format!("{}: {error}", scenario_path.display()))?
        .ancestors()
        .find(|path| path.join("Cargo.toml").is_file())
        .map(Path::to_path_buf)
        .ok_or_else(|| "не удалось определить корень репозитория Visual Lab".to_string())?;
    for scenario in &mut file.scenarios {
        for step in &mut scenario.steps {
            match &mut step.action {
                Action::AddMaterial { path, .. } => absolutize(path, &repository_root),
                Action::Capture {
                    assertion: Some(spec),
                    ..
                }
                | Action::Flicker { assertion: spec, .. } => {
                    if let Some(reference) = &mut spec.reference {
                        if !spec.reference_is_capture {
                            absolutize(reference, &repository_root);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    let controller = shell.controller().map_err(|error| error.message)?;
    let mut adapter = VisualScenarioAdapter {
        api: controller.api.clone(),
        shell: shell.clone(),
        run_id: layout.session_id.clone(),
        run_dir: run_dir.clone(),
        sequence: 0,
        materials: HashMap::new(),
        expected_agents: layout.participants.len().saturating_sub(1),
        expected_agent_ids: Vec::new(),
        render_generations: Default::default(),
        disconnected_sessions: HashMap::new(),
        last_command: None,
        last_command_at_ms: None,
        metric_sampler: Default::default(),
        started: Instant::now(),
        performance: Default::default(),
    };
    let results = presentator_visual_lab::runner::run(
        &file,
        layout.session_id.clone(),
        &run_dir,
        &mut adapter,
    )
    .map_err(|error| format!("Visual Lab runner: {error}"))?;
    let summary = format!(
        "VISUAL_LAB_SUITE status={:?} suite={} scenarios={} elapsed_ms={} results={}",
        results.status,
        results.suite,
        results.scenarios.len(),
        results.elapsed_ms,
        run_dir.join("results.json").display(),
    );
    if results.status.prevents_success() {
        Err(summary)
    } else {
        Ok(summary)
    }
}

fn absolutize(path: &mut PathBuf, root: &Path) {
    if path.is_relative() {
        *path = root.join(&*path);
    }
}

fn absolute_material_path(path: &Path) -> Result<PathBuf, StepFailure> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|error| StepFailure::fail(error.to_string()))?
            .join(path)
    };
    if !absolute.is_file() {
        return Err(StepFailure::fail(format!(
            "material не существует: {}",
            absolute.display()
        )));
    }
    let absolute = match absolute
        .to_str()
        .and_then(|value| value.strip_prefix(r"\\?\"))
    {
        Some(stripped) => PathBuf::from(stripped),
        None => absolute,
    };
    Ok(absolute)
}

struct VisualScenarioAdapter {
    api: Arc<ApplicationApi>,
    shell: Arc<ShellState>,
    run_id: String,
    run_dir: PathBuf,
    sequence: u64,
    materials: HashMap<String, MaterialId>,
    expected_agents: usize,
    expected_agent_ids: Vec<String>,
    /// Локальные player generations различаются после индивидуального Restore.
    /// Хранится только одна актуальная пара ShowId/generation на Agent.
    render_generations: HashMap<String, (u64, u64)>,
    disconnected_sessions: HashMap<String, u64>,
    last_command: Option<String>,
    last_command_at_ms: Option<u64>,
    metric_sampler: super::visual_lab_metrics::MetricSampler,
    started: Instant,
    performance: presentator_visual_lab::report::PerformanceReport,
}

impl VisualScenarioAdapter {
    fn submit(&mut self, command: UserCommand) -> Result<(), StepFailure> {
        let description = format!("{command:?}");
        embedded_submit(&self.api, command, &mut self.sequence).map_err(StepFailure::fail)?;
        self.last_command = Some(description.chars().take(2048).collect());
        self.last_command_at_ms = Some(presentator_visual_lab::report::now_ms());
        Ok(())
    }

    fn wait<T>(
        &self,
        timeout: Duration,
        what: &str,
        mut select: impl FnMut(&ApplicationSnapshotDto) -> Option<T>,
    ) -> Result<T, StepFailure> {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if let Some(value) = select(&self.api.snapshot()) {
                return Ok(value);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let snapshot = self.api.snapshot();
        let agents = snapshot
            .participation
            .agents
            .iter()
            .map(|agent| {
                format!(
                    "{}: connected={} authorized={} showing={} phase={:?} pending={} close_unconfirmed={} error={:?}",
                    agent.agent_id,
                    agent.connected,
                    agent.authorized,
                    agent.showing,
                    agent.phase,
                    agent.pending,
                    agent.close_unconfirmed,
                    agent.error,
                )
            })
            .collect::<Vec<_>>();
        Err(StepFailure::unconfirmed(format!(
            "{what}: timeout; playback={:?}; agents={agents:?}; lifecycle={:?}",
            snapshot.playback,
            self.lifecycle_diagnostics(),
        )))
    }

    fn manifest(&self) -> Result<presentator_visual_lab::LabManifest, StepFailure> {
        let text = std::fs::read_to_string(self.run_dir.join("manifest.json"))
            .map_err(|error| StepFailure::unknown(format!("manifest: {error}")))?;
        serde_json::from_str(&text)
            .map_err(|error| StepFailure::unknown(format!("manifest JSON: {error}")))
    }

    fn participant_manifest(
        &self,
        participant: &str,
    ) -> Result<presentator_visual_lab::ParticipantManifest, StepFailure> {
        let path = self
            .run_dir
            .join("participants")
            .join(format!("{participant}.json"));
        let text = std::fs::read_to_string(&path)
            .map_err(|error| StepFailure::unknown(format!("{}: {error}", path.display())))?;
        serde_json::from_str(&text)
            .map_err(|error| StepFailure::unknown(format!("{}: {error}", path.display())))
    }

    fn lifecycle_diagnostics(&self) -> Vec<String> {
        let Ok(manifest) = self.manifest() else {
            return vec!["Unknown: manifest unavailable".into()];
        };
        manifest
            .participants
            .iter()
            .filter(|participant| participant.agent_id.is_some())
            .map(|participant| {
                match self.participant_manifest(&participant.participant_id) {
                    Ok(actual) => format!(
                        "{} agent={:?} lifecycle={:?} render={:?}",
                        participant.participant_id, actual.agent_id, actual.lifecycle, actual.render
                    ),
                    Err(error) => format!("{}: Unknown: {}", participant.participant_id, error.diagnostic),
                }
            })
            .collect()
    }

    fn release_confirmed(&self, participant: Option<&str>) -> Result<bool, StepFailure> {
        let manifest = self.manifest()?;
        let participants: Vec<_> = manifest
            .participants
            .iter()
            .filter(|entry| entry.agent_id.is_some())
            .filter(|entry| {
                participant.is_some()
                    || entry.agent_id.as_ref().is_some_and(|agent_id| {
                        self.expected_agent_ids.contains(agent_id)
                    })
            })
            .filter(|entry| participant.is_none_or(|selected| selected == entry.participant_id))
            .collect();
        if participants.is_empty()
            || (participant.is_none() && participants.len() != self.expected_agents)
        {
            return Ok(false);
        }
        for entry in participants {
            let actual = self.participant_manifest(&entry.participant_id)?;
            let Some(lifecycle) = actual.lifecycle else {
                return Ok(false);
            };
            if !presentator_visual_lab::session::lifecycle_release_confirmed(
                Some(&lifecycle),
                actual.render.is_some(),
            ) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn manifest_background_ready(&self, participant: Option<&str>) -> Result<bool, StepFailure> {
        let manifest = self.manifest()?;
        let participants: Vec<_> = manifest
            .participants
            .iter()
            .filter(|entry| entry.agent_id.is_some())
            .filter(|entry| {
                participant.is_some()
                    || entry.agent_id.as_ref().is_some_and(|agent_id| {
                        self.expected_agent_ids.contains(agent_id)
                    })
            })
            .filter(|entry| participant.is_none_or(|selected| selected == entry.participant_id))
            .collect();
        if participants.is_empty()
            || (participant.is_none() && participants.len() != self.expected_agents)
        {
            return Ok(false);
        }
        Ok(participants
            .into_iter()
            .all(|entry| presentator_visual_lab::host::background_primary_ready(entry)))
    }

    fn render_expectations(
        &self,
        participant: Option<&str>,
    ) -> Result<std::collections::BTreeMap<String, RenderExpectation>, StepFailure> {
        let snapshot = self.api.snapshot();
        if snapshot.active_show.is_none() {
            return Ok(Default::default());
        }
        let manifest = self.manifest()?;
        let generation = snapshot.playback.engine_generation.to_u64();
        let material = snapshot.playback.material_sha256.clone();
        let mut expectations = std::collections::BTreeMap::new();
        for entry in manifest.participants.iter().filter(|entry| {
            entry.agent_id.is_some()
                && participant.is_none_or(|selected| selected == entry.participant_id)
                && (participant.is_some()
                    || entry.agent_id.as_ref().is_some_and(|agent_id| {
                        self.expected_agent_ids.contains(agent_id)
                    }))
                && entry.agent_id.as_ref().is_some_and(|agent_id| {
                    snapshot.participation.agents.iter().any(|agent| {
                        &agent.agent_id == agent_id && agent.connected && agent.authorized
                    })
                })
        }) {
            if entry.process_state == "failed" {
                return Err(StepFailure::unknown(format!(
                    "participant_manifest_invalid: {}: {}",
                    entry.participant_id,
                    entry.last_error.as_deref().unwrap_or("Unknown")
                )));
            }
            let agent_id = entry.agent_id.as_deref().unwrap_or_default();
            let navigation = snapshot
                .playback
                .agent_navigation
                .iter()
                .find(|navigation| navigation.agent_id == agent_id)
                .ok_or_else(|| {
                    StepFailure::fail(format!(
                        "participant_count_mismatch: {} не имеет active ShowId",
                        entry.participant_id
                    ))
                })?;
            expectations.insert(
                entry.participant_id.clone(),
                RenderExpectation {
                    show_id: navigation.show_id.to_u64(),
                    material_sha256: material.clone(),
                    generation: self
                        .render_generations
                        .get(agent_id)
                        .filter(|(show_id, _)| *show_id == navigation.show_id.to_u64())
                        .map(|(_, generation)| *generation)
                        .unwrap_or(generation),
                },
            );
        }
        let expected = if participant.is_some() {
            1
        } else {
            self.expected_agent_ids.iter().filter(|agent_id| {
                snapshot.participation.agents.iter().any(|agent| {
                    &agent.agent_id == *agent_id && agent.connected && agent.authorized
                })
            }).count()
        };
        if expectations.is_empty() || expectations.len() != expected {
            let manifest_agents = manifest.participants.iter().map(|entry| {
                format!("{}:{:?}", entry.participant_id, entry.agent_id)
            }).collect::<Vec<_>>();
            let active_agents = snapshot.active_show.as_ref().map(|active| {
                active.participants.values().map(|participant| {
                    format!("{}:{}:{:?}", participant.agent_id, participant.show_id, participant.phase)
                }).collect::<Vec<_>>()
            });
            let navigation_agents = snapshot.playback.agent_navigation.iter().map(|navigation| {
                format!("{}:{}", navigation.agent_id, navigation.show_id)
            }).collect::<Vec<_>>();
            return Err(StepFailure::fail(format!(
                "participant_count_mismatch: expected={expected} actual={} manifest={manifest_agents:?} active={active_agents:?} navigation={navigation_agents:?}",
                expectations.len()
            )));
        }
        Ok(expectations)
    }

    fn wait_render_identity(
        &self,
        participant: Option<&str>,
        timeout: Duration,
    ) -> Result<StepEvidence, StepFailure> {
        let expectations = self.render_expectations(participant)?;
        let expected_count = expectations.len();
        if expected_count == 0 {
            let participants = self.manifest().map(|manifest| {
                manifest
                    .participants
                    .iter()
                    .map(|participant| format!("{}:{:?}", participant.participant_id, participant.agent_id))
                    .collect::<Vec<_>>()
            });
            return Err(StepFailure::fail(format!(
                "empty_targets: ожидалось {} Agent, получено {}; participants={participants:?}",
                expected_count,
                expectations.len(),
            )));
        }
        let deadline = Instant::now() + timeout;
        loop {
            let mut evidence = StepEvidence {
                actual: format!("render identity confirmed on {} Agents", expectations.len()),
                ..Default::default()
            };
            let mut ready = true;
            for (participant, expected) in &expectations {
                let actual = self.participant_manifest(participant)?;
                let matches = actual.render.as_ref().is_some_and(|render| {
                    render.ready
                        && render.show_id == expected.show_id
                        && render.generation == expected.generation
                        && render.material_sha256.eq_ignore_ascii_case(&expected.material_sha256)
                });
                ready &= matches;
                evidence.identities.insert(
                    format!("{participant}:render_ready"),
                    matches.to_string(),
                );
                evidence.identities.insert(
                    format!("{participant}:expected_show_id"),
                    expected.show_id.to_string(),
                );
                evidence.identities.insert(
                    format!("{participant}:expected_generation"),
                    expected.generation.to_string(),
                );
                if let Some(render) = actual.render {
                    evidence.identities.insert(
                        format!("{participant}:show_id"),
                        render.show_id.to_string(),
                    );
                    evidence.identities.insert(
                        format!("{participant}:generation"),
                        render.generation.to_string(),
                    );
                    evidence.identities.insert(
                        format!("{participant}:material"),
                        render.material_sha256,
                    );
                }
            }
            if ready {
                return Ok(evidence);
            }
            if Instant::now() >= deadline {
                return Err(StepFailure::unconfirmed(format!(
                    "render identity timeout; evidence={evidence:?}; lifecycle={:?}",
                    self.lifecycle_diagnostics()
                )));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn remember_render_generations(
        &mut self,
        participant: Option<&str>,
        timeout: Duration,
    ) -> Result<(), StepFailure> {
        let targets = self
            .render_expectations(participant)?
            .into_iter()
            .map(|(participant, expected)| {
                self.participant_agent_id(&participant)
                    .map(|agent_id| (agent_id, expected))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let observed = self.wait(timeout, "current/render generation agreement", |snapshot| {
            if snapshot.active_show.as_ref().is_some_and(|active| active.restoring) {
                return None;
            }
            let mut observed = Vec::new();
            for (agent_id, expected) in &targets {
                let manifest = self.manifest().ok()?;
                let participant = manifest
                    .participants
                    .iter()
                    .find(|participant| participant.agent_id.as_deref() == Some(agent_id))?;
                let actual = self.participant_manifest(&participant.participant_id).ok()?;
                let current = actual.lifecycle.as_ref()?.current.as_ref()?;
                let render = actual.render.as_ref()?;
                if current.show_id != expected.show_id
                    || !current.material_sha256.eq_ignore_ascii_case(&expected.material_sha256)
                    || render.show_id != current.show_id
                    || render.generation != current.generation
                    || !render.ready
                {
                    return None;
                }
                observed.push((agent_id.clone(), current.show_id, current.generation));
            }
            Some(observed)
        })?;
        for (agent_id, show_id, generation) in observed {
            self.render_generations.insert(agent_id, (show_id, generation));
        }
        Ok(())
    }

    fn wait_manifest_ready(
        &self,
        timeout: Duration,
    ) -> Result<presentator_visual_lab::LabManifest, StepFailure> {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if let Ok(manifest) = self.manifest() {
                if manifest.session_id == self.run_id && manifest.ready {
                    return Ok(manifest);
                }
                if manifest.state == "failed" {
                    return Err(StepFailure::fail(
                        manifest
                            .last_error
                            .unwrap_or_else(|| "Visual Lab failed".into()),
                    ));
                }
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let diagnostic = self
            .manifest()
            .map(|manifest| {
                format!(
                    "state={} ready={} readiness={:?} visibility={:?}",
                    manifest.state, manifest.ready, manifest.readiness, manifest.visibility
                )
            })
            .unwrap_or_else(|failure| failure.diagnostic);
        Err(StepFailure::unconfirmed(format!(
            "Visual Lab factual readiness timeout: {diagnostic}"
        )))
    }

    fn wait_shown(&self, timeout: Duration) -> Result<(), StepFailure> {
        let expected = self.expected_agents;
        let expected_ids = self.expected_agent_ids.clone();
        self.wait(timeout, "connected Agents Shown; offline participation preserved", move |snapshot| {
            let connected = snapshot
                .participation
                .agents
                .iter()
                .filter(|agent| agent.connected && agent.authorized)
                .count();
            let active_shown = snapshot.active_show.as_ref().is_some_and(|active| {
                !active.closing
                    && active.participants.len() == expected
                    && expected_ids.iter().all(|agent_id| {
                        let Some(participant) = active.participants.get(agent_id) else { return false };
                        let connected = snapshot.participation.agents.iter().find(|agent| &agent.agent_id == agent_id);
                        if connected.is_some_and(|agent| agent.connected && agent.authorized) {
                            participant.online
                                && participant.phase == presentator_api::PresentationPhaseDto::Shown
                                && participant.show_id.to_u64() != 0
                        } else {
                            participant.show_id.to_u64() != 0 && !participant.online
                        }
                    })
            });
            (snapshot.playback.phase == PlaybackPhaseDto::Active
                && connected > 0
                && active_shown
                && snapshot
                    .participation
                    .agents
                    .iter()
                    .filter(|agent| agent.connected && agent.authorized)
                    .all(|agent| agent.showing))
            .then_some(())
        })?;
        Ok(())
    }

    fn wait_closed(&self, timeout: Duration) -> Result<(), StepFailure> {
        let deadline = Instant::now() + timeout;
        self.wait(timeout, "Close/release evidence", |snapshot| {
            (snapshot.active_show.is_none()
                && snapshot.participation.agents.iter().all(|agent| {
                    !agent.showing && !agent.close_pending && !agent.close_unconfirmed
                }))
            .then_some(())
        })?;
        self.wait(
            deadline.saturating_duration_since(Instant::now()),
            "Closed/ResourceReleased/BackgroundVisible/pins",
            |_| match self.release_confirmed(None) {
                Ok(true) => Some(()),
                Ok(false) => None,
                Err(_) => None,
            },
        )?;
        self.wait(
            deadline.saturating_duration_since(Instant::now()),
            "Reset primary StageHost manifest",
            |_| match self.manifest_background_ready(None) {
                Ok(true) => Some(()),
                Ok(false) | Err(_) => None,
            },
        )?;
        self.wait_manifest_ready(deadline.saturating_duration_since(Instant::now()))?;
        Ok(())
    }

    fn material(&self, name: &str) -> Result<MaterialId, StepFailure> {
        self.materials
            .get(name)
            .cloned()
            .ok_or_else(|| StepFailure::fail(format!("материал {name:?} не добавлен")))
    }

    fn participant_agent_id(&self, participant: &str) -> Result<String, StepFailure> {
        self.participant_manifest(participant)?
            .agent_id
            .ok_or_else(|| StepFailure::fail(format!("{participant}: AgentId недоступен")))
    }

    fn add_material(
        &mut self,
        path: &Path,
        name: &str,
        timeout: Duration,
    ) -> Result<StepEvidence, StepFailure> {
        let started = Instant::now();
        let path = absolute_material_path(path)?;
        let material_name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .ok_or_else(|| StepFailure::fail("material path не содержит имени файла"))?;
        self.submit(UserCommand::AddMaterials {
            files: vec![MaterialFileInput {
                path,
                name: Some(material_name.clone()),
            }],
        })?;
        let name_owned = material_name;
        let id = self.wait(
            timeout,
            "material preparation and Agent readiness",
            move |snapshot| {
                let material = snapshot
                    .materials
                    .items
                    .iter()
                    .find(|material| material.name == name_owned)?;
                let connected: Vec<_> = snapshot
                    .participation
                    .agents
                    .iter()
                    .filter(|agent| agent.connected && agent.authorized)
                    .collect();
                let agents_ready = !connected.is_empty()
                    && connected.iter().all(|agent| {
                        material
                            .agents
                            .get(&agent.agent_id)
                            .is_some_and(|ready| ready.ready)
                    });
                (material.status == PreparationStatusDto::Ready
                    && material.sha256.is_some()
                    && agents_ready)
                    .then(|| material.id.clone())
            },
        )?;
        self.materials.insert(name.into(), id.clone());
        let snapshot = self.api.snapshot();
        let material = snapshot.materials.items.iter().find(|material| material.id == id);
        let ready_agents = snapshot
            .participation
            .agents
            .iter()
            .filter(|agent| agent.connected && agent.authorized)
            .filter(|agent| material.is_some_and(|material| {
                material.agents.get(&agent.agent_id).is_some_and(|ready| ready.ready)
            }))
            .count();
        let kind = material.map(|material| material.kind.clone()).unwrap_or_default();
        let elapsed = started.elapsed().as_millis() as u64;
        match kind.as_str() {
            "image" => self.performance.image_prepare_ms = Some(elapsed),
            "pdf" => self.performance.pdf_prepare_ms = Some(elapsed),
            _ => {}
        }
        let mut evidence = StepEvidence {
            actual: format!("material {name} ready on {ready_agents} connected Agent"),
            ..Default::default()
        };
        evidence
            .identities
            .insert("material_id".into(), id.to_string());
        evidence
            .identities
            .insert("prepare_ms".into(), elapsed.to_string());
        Ok(evidence)
    }

    fn navigate(
        &mut self,
        action: &Action,
        timeout: Duration,
    ) -> Result<StepEvidence, StepFailure> {
        let before = self
            .api
            .snapshot()
            .playback
            .observed
            .as_ref()
            .and_then(|position| position.slide)
            .unwrap_or(1);
        let target = match action {
            Action::Next => before.saturating_add(1),
            Action::Previous => before.saturating_sub(1).max(1),
            Action::GoTo { slide } => *slide,
            _ => return Err(StepFailure::fail("не navigation action")),
        };
        let command = match action {
            Action::Next => UserCommand::Next,
            Action::Previous => UserCommand::Previous,
            Action::GoTo { slide } => UserCommand::GoToSlide { slide: *slide },
            _ => unreachable!(),
        };
        self.submit(command)?;
        self.wait(
            timeout,
            "navigation observed on every Agent",
            move |snapshot| {
                (snapshot
                    .playback
                    .observed
                    .as_ref()
                    .and_then(|position| position.slide)
                    == Some(target)
                    && snapshot
                        .participation
                        .agents
                        .iter()
                        .filter(|agent| agent.connected && agent.authorized)
                        .all(|agent| agent.current_slide == Some(target)))
                .then_some(())
            },
        )?;
        Ok(StepEvidence {
            actual: format!("page/slide {target} observed"),
            ..Default::default()
        })
    }

    fn expand(
        &mut self,
        participant: Option<&str>,
        timeout: Duration,
    ) -> Result<StepEvidence, StepFailure> {
        let started = Instant::now();
        let request_id = presentator_visual_lab::host::request_layout(&self.run_dir, participant)
            .map_err(StepFailure::fail)?;
        let deadline = Instant::now() + timeout;
        loop {
            if let Ok(text) = std::fs::read_to_string(self.run_dir.join("control.handled")) {
                if let Ok(response) = serde_json::from_str::<serde_json::Value>(&text) {
                    if response
                        .get("request_id")
                        .and_then(serde_json::Value::as_str)
                        == Some(request_id.as_str())
                    {
                        if response.get("status").and_then(serde_json::Value::as_str)
                            != Some("confirmed")
                        {
                            return Err(StepFailure::fail(format!(
                                "layout command rejected: {response}"
                            )));
                        }
                        break;
                    }
                }
            }
            if Instant::now() >= deadline {
                return Err(StepFailure::unconfirmed("layout command timeout"));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        self.wait_manifest_ready(timeout)?;
        if self.api.snapshot().active_show.is_some() {
            self.wait_render_identity(
                participant,
                deadline.saturating_duration_since(Instant::now()),
            )?;
        }
        let elapsed = started.elapsed().as_millis() as u64;
        self.performance.resize_ms = Some(elapsed);
        let mut evidence = StepEvidence {
            actual: format!("layout {:?} confirmed", participant),
            ..Default::default()
        };
        evidence
            .identities
            .insert("resize_ms".into(), elapsed.to_string());
        Ok(evidence)
    }

    fn force_reset(
        &mut self,
        participant: Option<&str>,
        timeout: Duration,
    ) -> Result<StepEvidence, StepFailure> {
        let deadline = Instant::now() + timeout;
        match participant {
            Some(participant) => {
                let agent_id = self.participant_agent_id(participant)?;
                self.submit(UserCommand::ForceResetAgentShow {
                    agent_id: agent_id.clone(),
                })?;
                self.wait(timeout, "individual ForceReset release", |snapshot| {
                    snapshot
                        .participation
                        .agents
                        .iter()
                        .find(|agent| agent.agent_id == agent_id)
                        .is_some_and(|agent| {
                            !agent.showing && !agent.close_pending && !agent.close_unconfirmed
                        })
                        .then_some(())
                })?;
                self.wait(
                    deadline.saturating_duration_since(Instant::now()),
                    "individual Reset ResourceReleased/BackgroundVisible/pins",
                    |_| match self.release_confirmed(Some(participant)) {
                        Ok(true) => Some(()),
                        Ok(false) => None,
                        Err(_) => None,
                    },
                )?;
                self.wait(
                    deadline.saturating_duration_since(Instant::now()),
                    "individual Reset primary StageHost manifest",
                    |_| match self.manifest_background_ready(Some(participant)) {
                        Ok(true) => Some(()),
                        Ok(false) | Err(_) => None,
                    },
                )?;
            }
            None => {
                self.submit(UserCommand::ForceResetShow)?;
                self.wait_closed(timeout)?;
            }
        }
        Ok(StepEvidence {
            actual: format!("ForceReset {:?} confirmed", participant),
            ..Default::default()
        })
    }

    fn restore(
        &mut self,
        participant: Option<&str>,
        timeout: Duration,
    ) -> Result<StepEvidence, StepFailure> {
        match participant {
            Some(participant) => self.submit(UserCommand::RestoreDevice {
                agent_id: self.participant_agent_id(participant)?,
            })?,
            None => self.submit(UserCommand::RestoreAll)?,
        }
        self.wait_shown(timeout)?;
        self.remember_render_generations(participant, timeout)?;
        Ok(StepEvidence {
            actual: format!("Restore {:?} confirmed", participant),
            ..Default::default()
        })
    }

    fn reconnect(
        &mut self,
        participant: &str,
        timeout: Duration,
    ) -> Result<StepEvidence, StepFailure> {
        let agent_id = self.participant_agent_id(participant)?;
        let showing = self.api.snapshot().active_show.is_some();
        self.submit(UserCommand::StopFleet)?;
        self.wait(timeout, "Fleet stopped for reconnect", |snapshot| {
            (!snapshot.fleet.server_running && !snapshot.sync.active && snapshot.sync.stop_confirmed)
                .then_some(())
        })?;
        self.submit(UserCommand::StartFleet {
            input: FleetStartInput {
                sync: SyncLimits {
                    max_parallel: 2,
                    rate_mbit: 0,
                },
            },
        })?;
        self.wait(timeout, "Fleet reconnect authorization", move |snapshot| {
            (snapshot.fleet.server_running
                && snapshot
                    .participation
                    .agents
                    .iter()
                    .find(|agent| agent.agent_id == agent_id)
                    .is_some_and(|agent| agent.connected && agent.authorized))
            .then_some(())
        })?;
        if showing {
            self.wait_shown(timeout)?;
            self.remember_render_generations(Some(participant), timeout)?;
        }
        Ok(StepEvidence {
            actual: format!("{participant} reconnected; processes preserved"),
            ..Default::default()
        })
    }

    fn disconnect_agent(
        &mut self,
        participant: &str,
        during: Option<&str>,
        material: Option<&str>,
        timeout: Duration,
    ) -> Result<StepEvidence, StepFailure> {
        let started = Instant::now();
        let agent_id = self.participant_agent_id(participant)?;
        let previous_session = self
            .api
            .snapshot()
            .fleet
            .agents
            .iter()
            .find(|agent| agent.agent_id == agent_id)
            .map(|agent| agent.session_id.to_u64())
            .filter(|session| *session != 0)
            .ok_or_else(|| StepFailure::fail("неизвестна SessionId до disconnect"))?;
        self.disconnected_sessions
            .insert(agent_id.clone(), previous_session);
        let controller = self
            .shell
            .controller()
            .map_err(|error| StepFailure::unknown(error.message))?;
        match during {
            Some("start" | "switch") => {
                let material = material.ok_or_else(|| StepFailure::fail("disconnect during Start требует material"))?;
                let material_id = self.material(material)?;
                self.submit(UserCommand::StartShow { material_id })?;
            }
            Some("close") => self.submit(UserCommand::CloseShow)?,
            None | Some("shown") => {}
            _ => return Err(StepFailure::fail("неизвестная фаза disconnect_agent")),
        }
        let pid = controller.disconnect_lab_agent(participant).map_err(StepFailure::fail)?;
        let starting = matches!(during, Some("start" | "switch"));
        let closing = during == Some("close");
        let failed_id = agent_id.clone();
        self.wait(timeout, "Agent disconnected; healthy Agents continue", move |snapshot| {
            let failed = snapshot
                .participation
                .agents
                .iter()
                .find(|agent| agent.agent_id == failed_id)?;
            if failed.connected {
                return None;
            }
            snapshot
                .participation
                .agents
                .iter()
                .filter(|agent| agent.agent_id != failed_id)
                .all(|agent| {
                    agent.connected
                        && agent.authorized
                        && if starting {
                            agent.showing
                                && agent.phase == Some(presentator_api::PresentationPhaseDto::Shown)
                        } else if closing {
                            !agent.showing && !agent.close_pending && !agent.close_unconfirmed
                        } else {
                            true
                        }
                })
                .then_some(())
        })?;
        if starting {
            let healthy = self.manifest()?.participants.iter().find(|entry| {
                entry.agent_id.as_deref().is_some_and(|id| id != agent_id)
            }).map(|entry| entry.participant_id.clone());
            if let Some(healthy) = healthy {
                self.wait_render_identity(
                    Some(&healthy),
                    (started + timeout).saturating_duration_since(Instant::now()),
                )?;
            }
        }
        Ok(StepEvidence {
            actual: format!("{participant} PID {pid} terminated; other Agents remain controlled"),
            ..Default::default()
        })
    }

    fn restore_agent_process(
        &mut self,
        participant: &str,
        timeout: Duration,
    ) -> Result<StepEvidence, StepFailure> {
        let agent_id = self.participant_agent_id(participant)?;
        let previous_session = self
            .disconnected_sessions
            .get(&agent_id)
            .copied()
            .ok_or_else(|| StepFailure::fail("SessionId до disconnect не сохранена"))?;
        let controller = self
            .shell
            .controller()
            .map_err(|error| StepFailure::unknown(error.message))?;
        let (previous, current) = controller
            .restore_lab_agent(participant, timeout)
            .map_err(StepFailure::fail)?;
        self.wait(timeout, "restored Agent authorized with new SessionId", |snapshot| {
            let authorized = snapshot
                .participation
                .agents
                .iter()
                .find(|agent| agent.agent_id == agent_id)
                .is_some_and(|agent| agent.connected && agent.authorized);
            let session_changed = snapshot
                .fleet
                .agents
                .iter()
                .find(|agent| agent.agent_id == agent_id)
                .is_some_and(|agent| {
                    let session = agent.session_id.to_u64();
                    session != 0 && session != previous_session
                });
            (authorized && session_changed).then_some(())
        })?;
        let current_session = self
            .api
            .snapshot()
            .fleet
            .agents
            .iter()
            .find(|agent| agent.agent_id == agent_id)
            .map(|agent| agent.session_id.to_u64())
            .unwrap_or(0);
        self.disconnected_sessions.remove(&agent_id);
        self.performance.stress.process_restarts = self.performance.stress.process_restarts.saturating_add(1);
        let mut evidence = StepEvidence {
            actual: format!(
                "{participant} process restored: previous_pid={previous} current_pid={current}; SessionId {previous_session} -> {current_session}"
            ),
            ..Default::default()
        };
        evidence.identities.extend([
            ("previous_session_id".into(), previous_session.to_string()),
            ("session_id".into(), current_session.to_string()),
        ]);
        Ok(evidence)
    }

    fn set_agent_participation(
        &mut self,
        participant: &str,
        enabled: bool,
        timeout: Duration,
    ) -> Result<StepEvidence, StepFailure> {
        let agent_id = self.participant_agent_id(participant)?;
        self.submit(UserCommand::SetAgentShowEnabled {
            agent_id: agent_id.clone(),
            enabled,
        })?;
        self.wait(timeout, "individual participation changed", move |snapshot| {
            snapshot
                .participation
                .agents
                .iter()
                .find(|agent| agent.agent_id == agent_id)
                .is_some_and(|agent| agent.show_enabled == enabled && (enabled || !agent.participating))
                .then_some(())
        })?;
        let agent_id = self.participant_agent_id(participant)?;
        if enabled {
            if !self.expected_agent_ids.contains(&agent_id) {
                self.expected_agent_ids.push(agent_id);
                self.expected_agent_ids.sort();
            }
        } else {
            self.expected_agent_ids.retain(|expected| expected != &agent_id);
        }
        self.expected_agents = self.expected_agent_ids.len();
        Ok(StepEvidence {
            actual: format!("{participant} show_enabled={enabled}"),
            ..Default::default()
        })
    }

    fn video(&mut self, control: &str, timeout: Duration) -> Result<StepEvidence, StepFailure> {
        let (control, playing) = match control.to_ascii_lowercase().as_str() {
            "play" | "start" => (VideoControlDto::Start, true),
            "pause" => (VideoControlDto::Pause, false),
            "resume" => (VideoControlDto::Resume, true),
            "stop" => (VideoControlDto::Stop, false),
            _ => {
                return Err(StepFailure::fail(format!(
                    "video control {control:?} не поддерживается"
                )))
            }
        };
        self.submit(UserCommand::VideoControl {
            agent_id: None,
            control,
        })?;
        self.wait(timeout, "video state observed", move |snapshot| {
            snapshot
                .playback
                .video
                .as_ref()
                .is_some_and(|video| video.playing == playing)
                .then_some(())
        })?;
        Ok(StepEvidence {
            actual: format!("video playing={playing}"),
            ..Default::default()
        })
    }
}

impl ScenarioControl for VisualScenarioAdapter {
    fn wait_ready(&mut self, timeout: Duration) -> Result<StepEvidence, StepFailure> {
        let deadline = Instant::now() + timeout;
        embedded_wait(
            &self.api,
            |_| self.shell.frontend_ready(),
            "Visual Lab frontend readiness",
        )
        .map_err(StepFailure::unconfirmed)?;
        if !self.api.snapshot().fleet.server_running {
            self.submit(UserCommand::StartFleet {
                input: FleetStartInput {
                    sync: SyncLimits {
                        max_parallel: 2,
                        rate_mbit: 0,
                    },
                },
            })?;
        }
        let expected = self.expected_agents;
        self.wait(timeout, "Fleet Agents authorized", move |snapshot| {
            (snapshot
                .participation
                .agents
                .iter()
                .filter(|agent| agent.connected && agent.authorized)
                .count()
                == expected)
                .then_some(())
        })?;
        let manifest = self.wait_manifest_ready(timeout)?;
        let mut expected_ids = manifest
            .participants
            .iter()
            .filter_map(|participant| participant.agent_id.clone())
            .collect::<Vec<_>>();
        expected_ids.sort();
        expected_ids.dedup();
        if expected_ids.len() != expected {
            return Err(StepFailure::fail(format!(
                "participant_count_mismatch: expected={expected} actual={}",
                expected_ids.len()
            )));
        }
        self.expected_agent_ids = expected_ids;
        self.wait(
            deadline.saturating_duration_since(Instant::now()),
            "configured Background readiness",
            |_| {
                self.expected_agent_ids.iter().all(|agent_id| {
                    self.manifest().ok().and_then(|manifest| {
                        manifest.participants.iter().find(|participant| {
                            participant.agent_id.as_ref() == Some(agent_id)
                        }).and_then(|participant| {
                            self.participant_manifest(&participant.participant_id).ok()
                        })
                    })
                    .and_then(|participant| participant.lifecycle)
                    .is_some_and(|lifecycle| lifecycle.background_ready == Some(true))
                }).then_some(())
            },
        )?;
        self.performance.startup_ms = Some(self.started.elapsed().as_millis() as u64);
        self.performance.time_to_ready_ms = manifest
            .ready_at_ms
            .map(|ready| ready.saturating_sub(manifest.started_at_ms));
        Ok(StepEvidence {
            actual: format!("ready: Operator + {expected} real Agents"),
            ..Default::default()
        })
    }

    fn execute(&mut self, action: &Action, timeout: Duration) -> Result<StepEvidence, StepFailure> {
        match action {
            Action::WaitReady => self.wait_ready(timeout),
            Action::AddMaterial { path, name } => self.add_material(path, name, timeout),
            Action::Start { material, repeated } => {
                let started = Instant::now();
                let result = (|| {
                    let deadline = started + timeout;
                    let material_id = self.material(material)?;
                    self.submit(UserCommand::StartShow {
                        material_id: material_id.clone(),
                    })?;
                    self.wait_shown(deadline.saturating_duration_since(Instant::now()))?;
                    self.remember_render_generations(
                        None,
                        deadline.saturating_duration_since(Instant::now()),
                    )?;
                    let mut evidence = self.wait_render_identity(
                        None,
                        deadline.saturating_duration_since(Instant::now()),
                    )?;
                    evidence.actual = format!("{material} Shown with render identity on connected Agents; offline participation preserved");
                    let elapsed = started.elapsed().as_millis() as u64;
                    self.performance.first_quality_frame_ms = Some(elapsed);
                    evidence
                        .identities
                        .insert("material_id".into(), material_id.to_string());
                    evidence
                        .identities
                        .insert("first_frame_ms".into(), elapsed.to_string());
                    Ok(evidence)
                })();
                let elapsed = started.elapsed().as_millis() as u64;
                record_operation(
                    &mut self.performance.stress.start,
                    &result,
                    elapsed,
                    !*repeated,
                );
                self.performance.stress.record_start(*repeated);
                result
            }
            Action::Preview { material } => {
                let material_id = self.material(material)?;
                self.submit(UserCommand::SelectPreviewMaterial {
                    material_id: Some(material_id.clone()),
                    slide: None,
                })?;
                self.wait(timeout, "static Preview without StartShow", move |snapshot| {
                    (snapshot.active_show.is_none()
                        && snapshot.preview.target_material_id.as_ref() == Some(&material_id)
                        && snapshot.preview.ready
                        && snapshot.preview.resource.is_some())
                    .then_some(())
                })?;
                Ok(StepEvidence {
                    actual: format!("{material} Preview selected without StartShow"),
                    ..Default::default()
                })
            }
            Action::Close => {
                let started = Instant::now();
                let result = (|| {
                    self.submit(UserCommand::CloseShow)?;
                    self.wait_closed(timeout)?;
                    Ok(StepEvidence {
                        actual: "Close, release and Background confirmed".into(),
                        ..Default::default()
                    })
                })();
                record_operation(
                    &mut self.performance.stress.close,
                    &result,
                    started.elapsed().as_millis() as u64,
                    true,
                );
                result
            }
            Action::Next | Action::Previous | Action::GoTo { .. } => self.navigate(action, timeout),
            Action::Video { control } => self.video(control, timeout),
            Action::WaitVideoPosition { minimum_seconds } => {
                let minimum = *minimum_seconds;
                self.wait(timeout, "video position", move |snapshot| {
                    snapshot
                        .playback
                        .video
                        .as_ref()
                        .is_some_and(|video| video.position_seconds >= minimum)
                        .then_some(())
                })?;
                Ok(StepEvidence {
                    actual: format!("video position >= {minimum}"),
                    ..Default::default()
                })
            }
            Action::Observe { duration_ms } => {
                let deadline = Instant::now() + Duration::from_millis((*duration_ms).min(10_000));
                while Instant::now() < deadline {
                    if self.api.snapshot().active_show.is_some() {
                        self.wait_shown(Duration::from_millis(50))?;
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                Ok(StepEvidence {
                    actual: format!("shown state observed for {} ms", duration_ms),
                    ..Default::default()
                })
            }
            Action::ForceReset { participant } => {
                let started = Instant::now();
                let result = self.force_reset(participant.as_deref(), timeout);
                record_operation(
                    &mut self.performance.stress.reset,
                    &result,
                    started.elapsed().as_millis() as u64,
                    true,
                );
                result
            }
            Action::Restore { participant } => self.restore(participant.as_deref(), timeout),
            Action::WaitShown { participant } => {
                self.wait_shown(timeout)?;
                self.remember_render_generations(participant.as_deref(), timeout)?;
                Ok(StepEvidence {
                    actual: format!("Shown/render identity observed for {participant:?} without a command"),
                    ..Default::default()
                })
            }
            Action::Reconnect { participant } => {
                let result = self.reconnect(participant, timeout);
                if result.is_ok() {
                    self.performance.stress.reconnects = self.performance.stress.reconnects.saturating_add(1);
                }
                result
            }
            Action::DisconnectAgent {
                participant,
                during,
                material,
            } => self.disconnect_agent(participant, during.as_deref(), material.as_deref(), timeout),
            Action::RestoreAgentProcess { participant } => self.restore_agent_process(participant, timeout),
            Action::SetAgentParticipation {
                participant,
                enabled,
            } => self.set_agent_participation(participant, *enabled, timeout),
            Action::Expand { participant } => self.expand(Some(participant), timeout),
            Action::RestoreLayout => self.expand(None, timeout),
            Action::Metrics { checkpoint } => {
                let sample = self
                    .metric_sampler
                    .sample(&self.run_dir, checkpoint, self.started)
                    .map_err(StepFailure::unknown)?;
                let processes = sample.processes.len();
                self.performance.stress.resources.push(sample);
                Ok(StepEvidence {
                    actual: format!("resource sample {checkpoint}: {processes} processes"),
                    ..Default::default()
                })
            }
            Action::SwitchingStress { .. } => Err(StepFailure::fail(
                "switching-stress должен быть развёрнут в отдельные Start steps",
            )),
            Action::Capture { .. } | Action::Flicker { .. } => {
                Err(StepFailure::fail("capture/flicker обрабатывается Lab runner"))
            }
        }
    }

    fn recover(&mut self, timeout: Duration) -> Result<StepEvidence, StepFailure> {
        if self.api.snapshot().active_show.is_some()
            || self
                .api
                .snapshot()
                .participation
                .agents
                .iter()
                .any(|agent| agent.showing || agent.close_pending || agent.close_unconfirmed)
        {
            self.submit(UserCommand::ForceResetShow)?;
        }
        self.wait_closed(timeout)?;
        let mut evidence = StepEvidence {
            actual: "recovery confirmed".into(),
            ..Default::default()
        };
        evidence
            .identities
            .insert("recovered".into(), "true".into());
        Ok(evidence)
    }

    fn capture_expectations(
        &mut self,
        participant: Option<&str>,
        expect_released: bool,
    ) -> Result<std::collections::BTreeMap<String, RenderExpectation>, StepFailure> {
        if expect_released {
            if let Some(participant) = participant {
                let agent_id = self.participant_agent_id(participant)?;
                let active = self.api.snapshot().active_show.is_some_and(|active| {
                    active.participants.contains_key(&agent_id)
                });
                if active {
                    return Err(StepFailure::unconfirmed(format!(
                        "release_unconfirmed: {participant} остаётся active participant"
                    )));
                }
                return Ok(Default::default());
            }
        }
        self.render_expectations(participant)
    }

    fn diagnostics(&mut self, context: &DiagnosticContext) -> Result<serde_json::Value, String> {
        let internal = self
            .shell
            .controller()
            .map_err(|error| error.message)?
            .runtime_snapshot();
        collect_diagnostics_bounded(
            self.api.clone(),
            internal,
            self.run_dir.clone(),
            context.clone(),
            self.last_command.clone(),
            self.last_command_at_ms,
            self.started.elapsed().as_millis() as u64,
        )
    }

    fn record_flicker(&mut self, report: presentator_visual_lab::report::FlickerReport) {
        self.performance.stress.flicker.push(report);
    }

    fn performance(&self) -> presentator_visual_lab::report::PerformanceReport {
        let mut performance = self.performance.clone();
        performance.stress.finish();
        performance
    }
}


fn record_operation(
    metrics: &mut presentator_visual_lab::report::OperationMetrics,
    result: &Result<StepEvidence, StepFailure>,
    elapsed_ms: u64,
    requested: bool,
) {
    if !requested {
        return;
    }
    metrics.requested = metrics.requested.saturating_add(1);
    match result {
        Ok(evidence) => {
            metrics.completed = metrics.completed.saturating_add(1);
            metrics.samples_ms.push(elapsed_ms);
            if evidence.identities.get("recovered").is_some_and(|value| value == "true") {
                metrics.recovered = metrics.recovered.saturating_add(1);
            }
        }
        Err(failure) => {
            if failure.status == presentator_visual_lab::report::OutcomeStatus::Unconfirmed {
                metrics.unconfirmed = metrics.unconfirmed.saturating_add(1);
            } else {
                metrics.failed = metrics.failed.saturating_add(1);
            }
            if failure.diagnostic.to_ascii_lowercase().contains("timeout") {
                metrics.timeouts = metrics.timeouts.saturating_add(1);
            }
        }
    }
}

fn collect_diagnostics_bounded(
    api: Arc<ApplicationApi>,
    internal: Arc<presentator_application::snapshot::ApplicationSnapshot>,
    run_dir: PathBuf,
    context: DiagnosticContext,
    last_command: Option<String>,
    last_command_at_ms: Option<u64>,
    run_elapsed_ms: u64,
) -> Result<serde_json::Value, String> {
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("visual-lab-diagnostic".into())
        .spawn(move || {
            let started = Instant::now();
            let result = collect_diagnostics(
                api,
                internal,
                run_dir,
                context,
                last_command,
                last_command_at_ms,
                run_elapsed_ms,
            );
            let mut value = result.unwrap_or_else(|error| {
                serde_json::json!({ "collection_error": error })
            });
            if let Some(object) = value.as_object_mut() {
                object.insert(
                    "collection_elapsed_ms".into(),
                    (started.elapsed().as_millis() as u64).into(),
                );
            }
            let _ = tx.try_send(value);
        })
        .map_err(|error| format!("diagnostic worker: {error}"))?;
    rx.recv_timeout(Duration::from_secs(2))
        .map_err(|error| format!("diagnostic collection deadline 2000 ms: {error}"))
}

fn collect_diagnostics(
    api: Arc<ApplicationApi>,
    internal: Arc<presentator_application::snapshot::ApplicationSnapshot>,
    run_dir: PathBuf,
    context: DiagnosticContext,
    last_command: Option<String>,
    last_command_at_ms: Option<u64>,
    run_elapsed_ms: u64,
) -> Result<serde_json::Value, String> {
    let snapshot = api.snapshot();
    let controller_recovery = internal.show.participants.iter().map(|(agent_id, participant)| {
        let recovery = participant.recovery.as_ref().map(|recovery| serde_json::json!({
            "phase": format!("{:?}", recovery.phase),
            "session_id": recovery.session_id,
            "intent_seq": recovery.intent_seq,
            "operation_id": recovery.operation_id,
            "open_attempts": recovery.open_attempts,
            "error": recovery.error,
            "resume_transition": recovery.resume_transition,
        }));
        let video_recovery = participant.video_recovery.as_ref().map(|recovery| serde_json::json!({
            "phase": format!("{:?}", recovery.phase),
            "session_id": recovery.session_id,
            "intent_seq": recovery.intent_seq,
            "operation_id": recovery.operation_id,
            "attempts": recovery.attempts,
            "error": recovery.error,
        }));
        (agent_id.clone(), serde_json::json!({
            "recovery": recovery,
            "video_recovery": video_recovery,
            "display_transition": participant.display_transition.as_ref().map(|transition| format!("{transition:?}")),
        }))
    }).collect::<serde_json::Map<_, _>>();
    let current_material = snapshot.active_show.as_ref().and_then(|active| {
        snapshot.materials.items.iter().find(|material| {
            material.sha256.as_deref().is_some_and(|sha| sha.eq_ignore_ascii_case(&active.material_sha256))
        })
    });
    let mut participants = serde_json::Map::new();
    let directory = run_dir.join("participants");
    for entry in std::fs::read_dir(&directory)
        .map_err(|error| format!("{}: {error}", directory.display()))?
        .take(16)
    {
        let path = entry.map_err(|error| error.to_string())?.path();
        if path.extension().and_then(|extension| extension.to_str()) != Some("json") {
            continue;
        }
        if std::fs::metadata(&path).map_err(|error| error.to_string())?.len() > 1024 * 1024 {
            return Err(format!("diagnostic manifest too large: {}", path.display()));
        }
        let text = std::fs::read_to_string(&path)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        let value: serde_json::Value = serde_json::from_str(&text)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        if value.get("session_id").and_then(serde_json::Value::as_str)
            != Some(context.run_id.as_str())
        {
            continue;
        }
        if let Some(id) = value.get("participant_id").and_then(serde_json::Value::as_str) {
            participants.insert(id.to_string(), value);
        }
    }
    let mut identities = vec![
        snapshot.playback.group_id.to_string(),
        snapshot.playback.engine_generation.to_string(),
        snapshot.playback.material_sha256.clone(),
    ];
    for navigation in &snapshot.playback.agent_navigation {
        identities.extend([
            navigation.show_id.to_string(),
            navigation.session_id.to_string(),
            navigation.agent_id.clone(),
        ]);
    }
    identities.retain(|identity| !identity.is_empty() && identity != "0");
    let mut journals = serde_json::Map::new();
    for (participant, manifest) in &participants {
        if let Some(profile) = manifest.get("profile").and_then(serde_json::Value::as_str) {
            journals.insert(
                participant.clone(),
                serde_json::Value::String(journal_excerpt(profile, &identities)),
            );
        }
    }
    Ok(serde_json::json!({
        "run_id": context.run_id,
        "scenario_id": context.scenario_id,
        "step_id": context.step_id,
        "utc_timestamp_ms": presentator_visual_lab::report::now_ms(),
        "step_elapsed_ms": context.elapsed_ms,
        "run_monotonic_elapsed_ms": run_elapsed_ms,
        "last_command": last_command.unwrap_or_else(|| "Unknown".into()),
        "last_command_at_ms": last_command_at_ms,
        "expected": context.expected,
        "actual": context.actual,
        "controller_playback": snapshot.playback,
        "active_show": snapshot.active_show,
        "controller_agents": snapshot.participation.agents,
        "controller_recovery": controller_recovery,
        "recovery_requests": internal.show.recovery_requests.iter().map(|request| serde_json::json!({
            "agent_id": request.agent_id,
            "session_id": request.session_id,
            "show_id": request.show_id,
            "operation_id": request.operation_id,
            "intent_seq": request.intent_seq,
            "material_sha256": request.file.sha256,
            "material_size": request.file.size,
            "display_mode": format!("{:?}", request.display_mode),
            "slide": request.slide,
            "total_slides": request.total_slides,
        })).collect::<Vec<_>>(),
        "current_material_readiness": current_material,
        "controller_sync": snapshot.sync,
        "runtime_metrics": snapshot.metrics,
        "expected_agents": snapshot.participation.agents.len(),
        "actual_participants": participants.len(),
        "participants": participants,
        "related_journal_events": journals,
        "collection_deadline_ms": 2000,
    }))
}

fn journal_excerpt(profile: &str, identities: &[String]) -> String {
    use std::io::{Read, Seek, SeekFrom};
    let Some(root) = std::env::var_os("APPDATA") else {
        return "Unavailable: APPDATA".into();
    };
    let path = PathBuf::from(root)
        .join("presenter")
        .join("profiles")
        .join(profile)
        .join("presentator.log");
    let mut file = match std::fs::File::open(&path) {
        Ok(file) => file,
        Err(error) => return format!("Unavailable: {error}"),
    };
    let length = match file.metadata() {
        Ok(metadata) => metadata.len(),
        Err(error) => return format!("Unavailable: {error}"),
    };
    if file.seek(SeekFrom::Start(length.saturating_sub(16 * 1024))).is_err() {
        return "Unavailable: seek".into();
    }
    let mut bytes = Vec::new();
    if let Err(error) = file.take(16 * 1024).read_to_end(&mut bytes) {
        return format!("Unavailable: {error}");
    }
    let text = String::from_utf8_lossy(&bytes);
    let mut omitted_sensitive = 0usize;
    let mut lines: Vec<String> = Vec::new();
    for line in text.lines() {
        let lower = line.to_ascii_lowercase();
        if ["hmac", "token", "secret", "invite", "certificate", "dpapi", "password"]
            .iter()
            .any(|needle| lower.contains(needle))
        {
            omitted_sensitive += 1;
            continue;
        }
        if identities.iter().any(|identity| line.contains(identity)) {
            lines.push(line.to_string());
        }
    }
    if lines.len() > 64 {
        lines = lines.split_off(lines.len() - 64);
    }
    if omitted_sensitive > 0 {
        lines.push(format!("[filtered sensitive lines: {omitted_sensitive}]"));
    }
    if lines.is_empty() {
        "Unknown: no matching events in bounded journal tail".into()
    } else {
        lines.join("\n")
    }
}
