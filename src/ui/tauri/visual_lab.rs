use super::lifecycle::{embedded_submit, embedded_wait};
use super::shell::ShellState;
use presentator_api::commands::{FleetStartInput, MaterialFileInput, SyncLimits, VideoControlDto};
use presentator_api::{
    ApplicationApi, ApplicationSnapshotDto, MaterialId, PlaybackPhaseDto, PreparationStatusDto,
    UserCommand,
};
use presentator_visual_lab::scenario::{Action, ScenarioControl, StepEvidence, StepFailure};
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
                } => {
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
    started: Instant,
    performance: presentator_visual_lab::report::PerformanceReport,
}

impl VisualScenarioAdapter {
    fn submit(&mut self, command: UserCommand) -> Result<(), StepFailure> {
        embedded_submit(&self.api, command, &mut self.sequence).map_err(StepFailure::fail)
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
        Err(StepFailure::unconfirmed(format!(
            "{what}: timeout; playback={:?}",
            self.api.snapshot().playback
        )))
    }

    fn manifest(&self) -> Result<presentator_visual_lab::LabManifest, StepFailure> {
        let text = std::fs::read_to_string(self.run_dir.join("manifest.json"))
            .map_err(|error| StepFailure::unknown(format!("manifest: {error}")))?;
        serde_json::from_str(&text)
            .map_err(|error| StepFailure::unknown(format!("manifest JSON: {error}")))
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
        self.wait(timeout, "all Agents Shown", move |snapshot| {
            let agents = snapshot
                .participation
                .agents
                .iter()
                .filter(|agent| agent.connected && agent.authorized)
                .count();
            (snapshot.playback.phase == PlaybackPhaseDto::Active
                && agents == expected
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
        self.wait(timeout, "Close/release evidence", |snapshot| {
            (snapshot.active_show.is_none()
                && snapshot.participation.agents.iter().all(|agent| {
                    !agent.showing && !agent.close_pending && !agent.close_unconfirmed
                }))
            .then_some(())
        })?;
        self.wait_manifest_ready(timeout)?;
        Ok(())
    }

    fn material(&self, name: &str) -> Result<MaterialId, StepFailure> {
        self.materials
            .get(name)
            .cloned()
            .ok_or_else(|| StepFailure::fail(format!("материал {name:?} не добавлен")))
    }

    fn participant_agent_id(&self, participant: &str) -> Result<String, StepFailure> {
        let path = self
            .run_dir
            .join("participants")
            .join(format!("{participant}.json"));
        let text = std::fs::read_to_string(&path)
            .map_err(|error| StepFailure::fail(format!("{}: {error}", path.display())))?;
        let manifest: presentator_visual_lab::ParticipantManifest = serde_json::from_str(&text)
            .map_err(|error| StepFailure::fail(format!("{}: {error}", path.display())))?;
        manifest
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
        let expected = self.expected_agents;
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
                let agents_ready = snapshot
                    .participation
                    .agents
                    .iter()
                    .filter(|agent| agent.connected && agent.authorized)
                    .all(|agent| {
                        material
                            .agents
                            .get(&agent.agent_id)
                            .is_some_and(|ready| ready.ready)
                    });
                (material.status == PreparationStatusDto::Ready
                    && material.sha256.is_some()
                    && agents_ready
                    && snapshot
                        .participation
                        .agents
                        .iter()
                        .filter(|agent| agent.connected && agent.authorized)
                        .count()
                        == expected)
                    .then(|| material.id.clone())
            },
        )?;
        self.materials.insert(name.into(), id.clone());
        let kind = self
            .api
            .snapshot()
            .materials
            .items
            .into_iter()
            .find(|material| material.id == id)
            .map(|material| material.kind)
            .unwrap_or_default();
        let elapsed = started.elapsed().as_millis() as u64;
        match kind.as_str() {
            "image" => self.performance.image_prepare_ms = Some(elapsed),
            "pdf" => self.performance.pdf_prepare_ms = Some(elapsed),
            _ => {}
        }
        let mut evidence = StepEvidence {
            actual: format!("material {name} ready on {expected} Agent"),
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
            (!snapshot.fleet.server_running).then_some(())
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
        }
        Ok(StepEvidence {
            actual: format!("{participant} reconnected; processes preserved"),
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
            Action::Start { material } => {
                let started = Instant::now();
                let material_id = self.material(material)?;
                self.submit(UserCommand::StartShow {
                    material_id: material_id.clone(),
                })?;
                self.wait_shown(timeout)?;
                let elapsed = started.elapsed().as_millis() as u64;
                self.performance.first_quality_frame_ms = Some(elapsed);
                let mut evidence = StepEvidence {
                    actual: format!("{material} Shown on all Agents"),
                    ..Default::default()
                };
                evidence
                    .identities
                    .insert("material_id".into(), material_id.to_string());
                evidence
                    .identities
                    .insert("first_frame_ms".into(), elapsed.to_string());
                Ok(evidence)
            }
            Action::Close => {
                self.submit(UserCommand::CloseShow)?;
                self.wait_closed(timeout)?;
                Ok(StepEvidence {
                    actual: "Close, release and Background confirmed".into(),
                    ..Default::default()
                })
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
                let deadline = Instant::now() + Duration::from_millis((*duration_ms).min(5_000));
                while Instant::now() < deadline {
                    self.wait_shown(Duration::from_millis(50))?;
                    std::thread::sleep(Duration::from_millis(50));
                }
                Ok(StepEvidence {
                    actual: format!("shown state observed for {} ms", duration_ms),
                    ..Default::default()
                })
            }
            Action::ForceReset { participant } => self.force_reset(participant.as_deref(), timeout),
            Action::Restore { participant } => self.restore(participant.as_deref(), timeout),
            Action::Reconnect { participant } => self.reconnect(participant, timeout),
            Action::Expand { participant } => self.expand(Some(participant), timeout),
            Action::RestoreLayout => self.expand(None, timeout),
            Action::Capture { .. } => Err(StepFailure::fail("capture обрабатывается Lab runner")),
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

    fn performance(&self) -> presentator_visual_lab::report::PerformanceReport {
        self.performance.clone()
    }
}
