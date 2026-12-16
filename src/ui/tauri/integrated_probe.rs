use std::path::PathBuf;
use std::sync::Arc;

use super::composition::ControllerState;
use super::lifecycle::{
    embedded_log, embedded_media_action, embedded_submit, embedded_wait, shared_chairman_probe,
    shared_physical_action, shared_wait_position, signal_external_input,
};
use presentator_api::commands::{DisplayModeDto, MediaControlDto, ShowTarget};
use presentator_api::{ApplicationApi, JsId, UserCommand};
use presentator_core::interactive::MediaIdentity;

struct ExternalInput {
    ready: PathBuf,
    done: PathBuf,
    sequence: u32,
}

impl ExternalInput {
    fn new() -> Result<Self, String> {
        Ok(Self {
            ready: std::env::var_os("PRESENTATOR_PROBE_CHAIRMAN_READY")
                .map(PathBuf::from)
                .ok_or("PRESENTATOR_PROBE_CHAIRMAN_READY для integrated probe не задан")?,
            done: std::env::var_os("PRESENTATOR_PROBE_CHAIRMAN_DONE")
                .map(PathBuf::from)
                .ok_or("PRESENTATOR_PROBE_CHAIRMAN_DONE для integrated probe не задан")?,
            sequence: 100,
        })
    }

    fn request(&mut self, api: &Arc<ApplicationApi>, action: &str) -> Result<String, String> {
        self.sequence += 1;
        let token = format!("integrated:{}:{action}", self.sequence);
        self.respond(api, &token)?;
        Ok(token)
    }

    fn respond(&mut self, api: &Arc<ApplicationApi>, token: &str) -> Result<String, String> {
        signal_external_input(api, &self.ready, &self.done, token)?;
        embedded_log(&format!("INTEGRATED144_INPUT token={token} completed=true"));
        Ok(token.to_string())
    }
}

fn route(name: &str) -> bool {
    std::env::var("PRESENTATOR_PROBE_INTEGRATED_ROUTES")
        .ok()
        .map(|routes| routes.split(',').any(|candidate| candidate.trim().eq_ignore_ascii_case(name)))
        .unwrap_or(true)
}

fn smoke() -> bool {
    std::env::var_os("PRESENTATOR_PROBE_INTEGRATED_SMOKE").is_some()
}

fn native_id(agent_ids: &[String]) -> &str {
    agent_ids.first().map(String::as_str).unwrap_or("")
}

fn wait_group(
    api: &Arc<ApplicationApi>,
    agent_ids: &[String],
    slide: u32,
    click: Option<i32>,
    what: &str,
) -> Result<(), String> {
    shared_wait_position(api, agent_ids, native_id(agent_ids), slide, click, what)
}

fn goto(
    api: &Arc<ApplicationApi>,
    agent_ids: &[String],
    sequence: &mut u64,
    slide: u32,
) -> Result<(), String> {
    embedded_submit(api, UserCommand::GoToSlide { slide }, sequence)?;
    wait_group(api, agent_ids, slide, None, "integrated absolute GoTo")?;
    embedded_log(&format!("INTEGRATED144_GOTO slide={slide} agents={}", agent_ids.len()));
    Ok(())
}

fn navigate(
    controller: &ControllerState,
    api: &Arc<ApplicationApi>,
    agent_ids: &[String],
    sequence: &mut u64,
    command: UserCommand,
    expected_slide: u32,
    expected_click: Option<i32>,
    label: &str,
) -> Result<(), String> {
    let before_effect = api.snapshot().playback.last_navigation.as_ref().map(|navigation| navigation.effect_id.clone());
    let before_observation = controller.ooxml.last_observation();
    let standalone = api.snapshot().playback.standalone;
    let started = std::time::Instant::now();
    embedded_submit(api, command, sequence)?;
    embedded_wait(api, |snapshot| {
        if standalone {
            trusted_navigation_completed(controller, before_observation.clone(), expected_slide, expected_click)
        } else {
            snapshot.playback.last_navigation.as_ref().is_some_and(|navigation| {
                Some(navigation.effect_id.clone()) != before_effect
            })
        }
    }, "integrated semantic navigation outcome")?;
    let observation = api.snapshot().playback.last_navigation.as_ref().map(|navigation| navigation.outcome.clone())
        .or_else(|| controller.ooxml.last_observation().and_then(|observation| observation.navigation).map(|navigation| format!("{:?}", navigation.outcome)))
        .ok_or("integrated navigation outcome missing")?;
    let actual = api.snapshot().playback.observed.clone();
    if actual.as_ref().and_then(|position| position.slide) != Some(expected_slide) {
        return Err(format!(
            "integrated {label}: slide mismatch actual={actual:?} expected={expected_slide} navigation={:?} agents={:?}",
            observation,
            api.snapshot().playback.agent_navigation
        ));
    }
    wait_group(api, agent_ids, expected_slide, expected_click, "integrated Native/Raster navigation")?;
    embedded_log(&format!(
        "INTEGRATED144_NAV label={label} slide={expected_slide} click={expected_click:?} semantic={:?} position={actual:?} elapsed_ms={}",
        observation,
        started.elapsed().as_millis()
    ));
    Ok(())
}

fn trusted_navigation_completed(
    controller: &ControllerState,
    before: Option<presentator_api::OoxmlPlayerObservation>,
    slide: u32,
    click: Option<i32>,
) -> bool {
    controller.ooxml.last_observation().is_some_and(|observation| {
        Some(observation.clone()) != before
            && observation.effect_id.is_some()
            && observation.observed_slide == Some(slide)
            && click.is_none_or(|click| observation.observed_step == Some(click))
            && observation.navigation.is_some()
    })
}

fn click_link(
    controller: &ControllerState,
    api: &Arc<ApplicationApi>,
    agent_ids: &[String],
    external: &mut ExternalInput,
    source_slide: u32,
    name: &str,
    target_slide: u32,
) -> Result<(), String> {
    let before_effect = api.snapshot().playback.last_navigation.as_ref().map(|navigation| navigation.effect_id.clone());
    let before_observation = controller.ooxml.last_observation();
    let standalone = api.snapshot().playback.standalone;
    let started = std::time::Instant::now();
    external.request(api, &format!("click:{source_slide}:{name}"))?;
    embedded_wait(api, |snapshot| {
        if standalone {
            trusted_navigation_completed(controller, before_observation.clone(), target_slide, None)
        } else {
            snapshot.playback.last_navigation.as_ref().is_some_and(|navigation| {
                Some(navigation.effect_id.clone()) != before_effect
            })
        }
    }, "integrated hyperlink semantic outcome")?;
    let actual = api.snapshot().playback.observed.clone();
    if actual.as_ref().and_then(|position| position.slide) != Some(target_slide) {
        return Err(format!(
            "integrated hyperlink {name}: actual={actual:?} target={target_slide} observation={:?}",
            controller.ooxml.last_observation()
        ));
    }
    wait_group(api, agent_ids, target_slide, None, "integrated hyperlink group")?;
    embedded_log(&format!(
        "INTEGRATED144_LINK source={source_slide} name={name} target={target_slide} elapsed_ms={} semantic={:?}",
        started.elapsed().as_millis(),
        api.snapshot().playback.last_navigation.as_ref().map(|navigation| navigation.outcome.clone())
    ));
    Ok(())
}

fn click_trigger(
    controller: &ControllerState,
    api: &Arc<ApplicationApi>,
    agent_ids: &[String],
    external: &mut ExternalInput,
    source_slide: u32,
    name: &str,
    require_native: bool,
) -> Result<(), String> {
    let before_effect = api.snapshot().playback.last_navigation.as_ref().map(|navigation| navigation.effect_id.clone());
    let started = std::time::Instant::now();
    external.request(api, &format!("click:{source_slide}:{name}"))?;
    embedded_wait(api, |snapshot| {
        snapshot.playback.last_navigation.as_ref().is_some_and(|navigation| {
            Some(navigation.effect_id.clone()) != before_effect && navigation.outcome == "trigger_started"
        })
    }, "integrated trigger semantic outcome")?;
    if api.snapshot().playback.observed.as_ref().and_then(|position| position.slide) != Some(source_slide) {
        return Err(format!("integrated trigger {name} caused ordinary navigation"));
    }
    if require_native && !agent_ids.is_empty() {
        embedded_wait(api, |snapshot| {
            snapshot.playback.last_navigation.as_ref().is_some_and(|navigation| {
                navigation.outcome == "trigger_started"
                    && navigation.native_action_count > 0
                    && navigation.synchronization == "animation_step_observed"
            })
        }, "integrated Native trigger observation")?;
    }
    wait_group(api, agent_ids, source_slide, None, "integrated trigger group slide")?;
    embedded_log(&format!(
        "INTEGRATED144_TRIGGER slide={source_slide} name={name} native_required={require_native} elapsed_ms={} synchronization={:?} player_generation={:?}",
        started.elapsed().as_millis(),
        api.snapshot().playback.last_navigation.as_ref().map(|navigation| navigation.synchronization.clone()),
        controller.ooxml.last_observation().map(|observation| observation.engine_generation)
    ));
    Ok(())
}

fn negative_trigger_click(
    controller: &ControllerState,
    api: &Arc<ApplicationApi>,
    external: &mut ExternalInput,
    source_slide: u32,
    name: &str,
) -> Result<(), String> {
    let before_effect = api.snapshot().playback.last_navigation.as_ref().map(|navigation| navigation.effect_id.clone());
    let _ = controller;
    external.request(api, &format!("click:{source_slide}:{name}:negative"))?;
    std::thread::sleep(std::time::Duration::from_millis(800));
    if api.snapshot().playback.last_navigation.as_ref().is_some_and(|navigation| {
        Some(navigation.effect_id.clone()) != before_effect && navigation.outcome == "trigger_started"
    }) {
        return Err(format!("negative trigger {name} was activated"));
    }
    embedded_log(&format!(
        "INTEGRATED144_TRIGGER_NEGATIVE slide={source_slide} name={name} activated=false actual={:?}",
        api.snapshot().playback.observed
    ));
    Ok(())
}

fn assign_chairman(
    api: &Arc<ApplicationApi>,
    external: &mut ExternalInput,
    agent_ids: &[String],
    sequence: &mut u64,
) -> Result<(), String> {
    let native = native_id(agent_ids);
    if native.is_empty() {
        return Ok(());
    }
    embedded_submit(api, UserCommand::SetChairman { agent_id: native.into() }, sequence)?;
    external.request(api, "prepare-chairman")?;
    embedded_wait(api, |snapshot| {
        snapshot.active_show.as_ref().is_some_and(|show| {
            show.chairman_agent_id.as_deref() == Some(native) && show.chairman_status.as_deref() == Some("active")
        }) && snapshot.navigation.next.available
    }, "integrated Chairman assignment")?;
    embedded_log(&format!("INTEGRATED144_CHAIRMAN assign agent={native} operator_navigation=true"));
    Ok(())
}

fn revoke_chairman(api: &Arc<ApplicationApi>, agent_ids: &[String], sequence: &mut u64) -> Result<(), String> {
    let native = native_id(agent_ids);
    if native.is_empty() {
        return Ok(());
    }
    embedded_submit(api, UserCommand::CancelChairman, sequence)?;
    embedded_wait(api, |snapshot| {
        snapshot.active_show.as_ref().is_some_and(|show| show.chairman_agent_id.is_none())
            && snapshot.participation.agents.iter().any(|agent| {
                agent.agent_id == native && agent.connected && agent.showing
            })
    }, "integrated Chairman revoke")?;
    embedded_log("INTEGRATED144_CHAIRMAN revoke participant_preserved=true");
    Ok(())
}

fn close_show(
    controller: &ControllerState,
    api: &Arc<ApplicationApi>,
    sequence: &mut u64,
    label: &str,
) -> Result<(), String> {
    let stale = controller.ooxml.last_observation();
    let started = std::time::Instant::now();
    embedded_submit(api, UserCommand::CloseShow, sequence)?;
    embedded_wait(api, |snapshot| snapshot.playback.phase == presentator_api::PlaybackPhaseDto::Idle, "integrated Close")?;
    if let Some(observation) = stale {
        if controller.ooxml.observe(observation).is_ok() {
            return Err(format!("stale OOXML observation accepted after {label} Close"));
        }
    }
    let diagnostics = controller.ooxml.diagnostics();
    if diagnostics != (0, 0, 0) {
        return Err(format!("integrated {label} Close retained resources: {diagnostics:?}"));
    }
    embedded_log(&format!(
        "INTEGRATED144_CLOSE label={label} close_ms={} leases=0 players=0 operations=0 stale_rejected=true",
        started.elapsed().as_millis()
    ));
    Ok(())
}

fn reopen_show(
    api: &Arc<ApplicationApi>,
    agent_ids: &[String],
    material_id: &JsId,
    sequence: &mut u64,
    label: &str,
) -> Result<String, String> {
    let command = if agent_ids.is_empty() {
        UserCommand::StartShow { material_id: material_id.clone() }
    } else {
        UserCommand::StartShowSelected {
            material_id: material_id.clone(),
            targets: vec![
                ShowTarget { agent_id: agent_ids[0].clone(), display_mode: Some(DisplayModeDto::Native) },
                ShowTarget { agent_id: agent_ids[1].clone(), display_mode: Some(DisplayModeDto::Raster) },
            ],
        }
    };
    embedded_submit(api, command, sequence)?;
    embedded_wait(api, |snapshot| {
        snapshot.playback.phase == presentator_api::PlaybackPhaseDto::Active
            && snapshot.playback.observed.as_ref().and_then(|position| position.slide) == Some(1)
            && agent_ids.iter().all(|agent_id| {
                snapshot.participation.agents.iter().any(|agent| {
                    &agent.agent_id == agent_id && agent.showing && agent.current_slide == Some(1)
                })
            })
    }, "integrated reopen")?;
    let generation = api.snapshot().playback.engine_generation.to_string();
    embedded_log(&format!("INTEGRATED144_REOPEN label={label} generation={generation} slide=1"));
    Ok(generation)
}

fn close_reopen(
    controller: &ControllerState,
    api: &Arc<ApplicationApi>,
    agent_ids: &[String],
    material_id: &JsId,
    sequence: &mut u64,
    label: &str,
) -> Result<String, String> {
    close_show(controller, api, sequence, label)?;
    reopen_show(api, agent_ids, material_id, sequence, label)
}

fn media_identity(controller: &ControllerState, slide: u32) -> Result<(String, MediaIdentity), String> {
    controller.ooxml.media_identity(slide).ok_or_else(|| format!("integrated media identity missing on slide {slide}"))
}

fn scoped_native_mute(
    api: &Arc<ApplicationApi>,
    agent_ids: &[String],
    sequence: &mut u64,
    slide: u32,
    muted: bool,
) -> Result<(), String> {
    let agent_id = native_id(agent_ids);
    if agent_id.is_empty() {
        return Ok(());
    }
    embedded_submit(api, UserCommand::EmbeddedMediaControl {
        slide,
        shape_id: 6,
        control: if muted { MediaControlDto::Mute } else { MediaControlDto::Unmute },
        agent_id: Some(agent_id.into()),
    }, sequence)?;
    embedded_wait(api, |snapshot| {
        snapshot.participation.agents.iter().any(|agent| {
            agent.agent_id == agent_id
                && agent.embedded_muted_by_shape.get(&6) == Some(&muted)
        })
    }, "scoped Native MediaFormat.Muted readback")?;
    embedded_log(&format!("INTEGRATED144_SCOPED_MUTE agent={agent_id} slide={slide} shape=6 muted={muted}"));
    Ok(())
}

fn exercise_media(
    controller: &ControllerState,
    api: &Arc<ApplicationApi>,
    agent_ids: &[String],
    sequence: &mut u64,
    external: &mut ExternalInput,
    slide: u32,
    object_name: &str,
    automatic: bool,
) -> Result<(), String> {
    let (player, identity) = media_identity(controller, slide)?;
    if automatic {
        std::thread::sleep(std::time::Duration::from_millis(1200));
        if slide == 8 && std::env::var_os("PRESENTATOR_PROBE_INTEGRATED_PHASES").is_some() {
            for (phase, delay_ms) in [("red", 0), ("green", 3300), ("blue", 3600)] {
                if delay_ms > 0 {
                    std::thread::sleep(std::time::Duration::from_millis(delay_ms));
                }
                external.request(api, &format!("capture:media-{phase}"))?;
            }
        }
    } else {
        std::thread::sleep(std::time::Duration::from_millis(700));
        let before = controller.ooxml.last_observation();
        external.request(api, &format!("click:{slide}:{object_name}:media-before-check"))?;
        embedded_wait(api, |_| {
            controller.ooxml.last_observation().is_some_and(|observation| {
                Some(observation.clone()) != before
                    && observation.media.as_ref().is_some_and(|media| {
                        media.media == identity && media.control == MediaControlDto::Play && media.playing
                    })
            })
        }, "integrated on-click media")?;
        if api.snapshot().playback.observed.as_ref().and_then(|position| position.slide) != Some(slide) {
            return Err(format!("media click on slide {slide} caused Next"));
        }
    }
    let paused = embedded_media_action(controller, api, &player, &identity, MediaControlDto::Pause, &format!("s{slide}-pause"))?;
    if paused.position_ms == Some(0) {
        return Err(format!("media slide {slide} did not advance before Pause"));
    }
    embedded_media_action(controller, api, &player, &identity, MediaControlDto::Resume, &format!("s{slide}-resume"))?;
    if slide == 10 {
        embedded_media_action(controller, api, &player, &identity, MediaControlDto::Mute, "s10-group-mute")?;
        embedded_media_action(controller, api, &player, &identity, MediaControlDto::Unmute, "s10-group-unmute")?;
        scoped_native_mute(api, agent_ids, sequence, slide, true)?;
        external.request(api, "assert-local-media-muted:10:false")?;
        scoped_native_mute(api, agent_ids, sequence, slide, false)?;
    }
    let stopped = embedded_media_action(controller, api, &player, &identity, MediaControlDto::Stop, &format!("s{slide}-stop"))?;
    if stopped.playing || stopped.position_ms != Some(0) {
        return Err(format!("media Stop did not reset slide {slide}: {stopped:?}"));
    }
    embedded_media_action(controller, api, &player, &identity, MediaControlDto::Restart, &format!("s{slide}-restart"))?;
    std::thread::sleep(std::time::Duration::from_millis(500));
    let restarted = embedded_media_action(controller, api, &player, &identity, MediaControlDto::Pause, &format!("s{slide}-restart-progress"))?;
    if restarted.position_ms == Some(0) {
        return Err(format!("media Restart did not advance on slide {slide}"));
    }
    embedded_media_action(controller, api, &player, &identity, MediaControlDto::Resume, &format!("s{slide}-restart-resume"))?;
    embedded_log(&format!("INTEGRATED144_MEDIA slide={slide} automatic={automatic} pause_resume=true stop=true restart_progress=true"));
    Ok(())
}

fn run_r0(
    controller: &ControllerState,
    api: &Arc<ApplicationApi>,
    agent_ids: &[String],
    generation: &str,
    sequence: &mut u64,
) -> Result<(), String> {
    embedded_log("INTEGRATED144_ROUTE R0 begin");
    if agent_ids.is_empty() {
        navigate(controller, api, agent_ids, sequence, UserCommand::Next, 2, Some(0), "r0-next")?;
        navigate(controller, api, agent_ids, sequence, UserCommand::Previous, 1, Some(0), "r0-previous")?;
        navigate(controller, api, agent_ids, sequence, UserCommand::Next, 2, Some(0), "r0-next-again")?;
    } else {
        shared_chairman_probe(api, agent_ids, generation, sequence)?;
    }
    embedded_log("INTEGRATED144_ROUTE R0 pass");
    Ok(())
}

fn run_r1(
    controller: &ControllerState,
    api: &Arc<ApplicationApi>,
    agent_ids: &[String],
    external: &mut ExternalInput,
    sequence: &mut u64,
) -> Result<(), String> {
    embedded_log("INTEGRATED144_ROUTE R1 begin");
    let concurrent_only = std::env::var_os("PRESENTATOR_PROBE_INTEGRATED_CONCURRENT_ONLY").is_some();
    if !concurrent_only {
    goto(api, agent_ids, sequence, 1)?;
    click_link(controller, api, agent_ids, external, 1, "MENU_ANIM", 3)?;
    for step in 1..=3 {
        navigate(controller, api, agent_ids, sequence, UserCommand::Next, 3, Some(step), &format!("r1-sequence-{step}"))?;
        std::thread::sleep(std::time::Duration::from_millis(750));
    }
    navigate(controller, api, agent_ids, sequence, UserCommand::Next, 4, None, "r1-sequence-to-fade")?;
    if !agent_ids.is_empty() {
        embedded_wait(api, |snapshot| {
            snapshot.participation.agents.iter().any(|agent| {
                agent.agent_id == native_id(agent_ids)
                    && agent.current_slide == Some(4)
                    && agent.current_position.as_ref().is_some_and(|position| position.click == Some(0))
            })
        }, "Native automatic Fade keeps ClickIndex zero")?;
    }
    external.request(api, "capture:fade-start")?;
    std::thread::sleep(std::time::Duration::from_millis(800));
    external.request(api, "capture:fade-middle")?;
    click_link(controller, api, agent_ids, external, 4, "FADE_EXIT", 15)?;
    let history = api.snapshot().playback.navigation_history.len();
    std::thread::sleep(std::time::Duration::from_millis(4500));
    if api.snapshot().playback.observed.as_ref().and_then(|position| position.slide) != Some(15)
        || api.snapshot().playback.navigation_history.len() != history
    {
        return Err("stale Auto Fade callback changed slide 15 or appended navigation".into());
    }
    click_link(controller, api, agent_ids, external, 15, "S15_lastslideviewed", 4)?;
    click_link(controller, api, agent_ids, external, 4, "FADE_EXIT", 15)?;
    click_link(controller, api, agent_ids, external, 15, "FINAL_HOME", 1)?;
    }
    if !smoke() && !agent_ids.is_empty() {
        goto(api, agent_ids, sequence, 3)?;
        assign_chairman(api, external, agent_ids, sequence)?;
        let history = api.snapshot().playback.navigation_history.len();
        embedded_submit(api, UserCommand::Next, sequence)?;
        external.respond(api, "20:next")?;
        embedded_wait(api, |snapshot| {
            snapshot.playback.navigation_history.len() == history + 2
                && snapshot.playback.observed.as_ref().is_some_and(|position| position.slide == Some(3))
                && snapshot.participation.agents.iter().any(|agent| {
                    agent.agent_id == native_id(agent_ids) && agent.current_slide == Some(3)
                })
        }, "integrated concurrent Operator/Chairman animation outcomes")?;
        let snapshot = api.snapshot();
        let entries = &snapshot.playback.navigation_history[history..];
        if entries.len() != 2
            || entries[0].operation_id == entries[1].operation_id
            || !entries.iter().any(|entry| entry.source.as_deref() == Some("operator"))
            || !entries.iter().any(|entry| entry.source.as_deref() == Some("chairman_explicit"))
        {
            return Err(format!("integrated concurrent identity mismatch: {entries:?}"));
        }
        let chairman = entries.iter().find(|entry| entry.source.as_deref() == Some("chairman_explicit")).expect("checked");
        let unknown = match chairman.outcome.as_str() {
            "animation_completed" => {
                embedded_wait(api, |snapshot| {
                    snapshot.playback.last_navigation.as_ref().is_some_and(|navigation| {
                        navigation.operation_id == chairman.operation_id
                            && navigation.synchronization == "visual_phase_unknown"
                    }) && snapshot.playback.agent_navigation.iter().any(|agent| {
                        agent.agent_id == native_id(agent_ids)
                            && agent.visual_phase_unknown
                            && agent.requires_reconciliation
                    })
                }, "explicit completion must publish Unknown phase")?;
                true
            }
            "animation_started" => {
                embedded_wait(api, |snapshot| {
                    snapshot.playback.observed.as_ref().is_some_and(|position| position.slide == Some(3) && position.click == Some(2))
                        && snapshot.participation.agents.iter().any(|agent| {
                            agent.agent_id == native_id(agent_ids)
                                && agent.current_position.as_ref().is_some_and(|position| position.click == Some(2))
                        })
                }, "second animation group after settled effect")?;
                false
            }
            other => return Err(format!("unexpected Chairman animation outcome: {other}")),
        };
        navigate(controller, api, agent_ids, sequence, UserCommand::Previous, 3, None, "r1-rapid-previous")?;
        navigate(controller, api, agent_ids, sequence, UserCommand::Next, 3, None, "r1-rapid-next")?;
        revoke_chairman(api, agent_ids, sequence)?;
        embedded_log(&format!("INTEGRATED144_CONCURRENT accepted=2 coalesced=false slide=3 second_outcome={} visual_phase_unknown={unknown}", chairman.outcome));
    }
    embedded_log("INTEGRATED144_ROUTE R1 pass");
    Ok(())
}

fn run_r2(
    controller: &ControllerState,
    api: &Arc<ApplicationApi>,
    agent_ids: &[String],
    material_id: &JsId,
    external: &mut ExternalInput,
    sequence: &mut u64,
    current_generation: &mut String,
) -> Result<(), String> {
    embedded_log("INTEGRATED144_ROUTE R2 begin");
    goto(api, agent_ids, sequence, 5)?;
    if !smoke() {
        assign_chairman(api, external, agent_ids, sequence)?;
    }
    click_trigger(controller, api, agent_ids, external, 5, "TriggerA", true)?;
    click_trigger(controller, api, agent_ids, external, 5, "TriggerB", true)?;
    if !smoke() && !agent_ids.is_empty() {
        if api.snapshot().active_show.as_ref().and_then(|show| show.chairman_agent_id.as_deref()) != Some(native_id(agent_ids)) {
            return Err("Operator trigger revoked Chairman".into());
        }
        *current_generation = close_reopen(controller, api, agent_ids, material_id, sequence, "r2-trigger-reentry")?;
        goto(api, agent_ids, sequence, 5)?;
        click_trigger(controller, api, agent_ids, external, 5, "TriggerA", true)?;
        click_trigger(controller, api, agent_ids, external, 5, "TriggerB", true)?;
        navigate(controller, api, agent_ids, sequence, UserCommand::Next, 6, Some(0), "r2-main-sequence-dummy")?;
    } else {
        goto(api, agent_ids, sequence, 6)?;
    }
    click_trigger(controller, api, agent_ids, external, 6, "TriggerGroup", false)?;
    std::thread::sleep(std::time::Duration::from_millis(800));
    click_trigger(controller, api, agent_ids, external, 6, "TriggerGroup", false)?;
    if !smoke() {
        std::thread::sleep(std::time::Duration::from_millis(800));
        click_trigger(controller, api, agent_ids, external, 6, "TriggerGroup", false)?;
        *current_generation = close_reopen(controller, api, agent_ids, material_id, sequence, "r2-visibility-hidden-reset")?;
        goto(api, agent_ids, sequence, 7)?;
        negative_trigger_click(controller, api, external, 7, "InitiallyHiddenTrigger")?;
        *current_generation = close_reopen(controller, api, agent_ids, material_id, sequence, "r2-visibility-covered-reset")?;
        goto(api, agent_ids, sequence, 7)?;
        negative_trigger_click(controller, api, external, 7, "OpaqueBlocker")?;
        *current_generation = close_reopen(controller, api, agent_ids, material_id, sequence, "r2-visibility-positive-reset")?;
    }
    goto(api, agent_ids, sequence, 7)?;
    navigate(controller, api, agent_ids, sequence, UserCommand::Next, 7, Some(1), "r2-visibility-main-reveal")?;
    std::thread::sleep(std::time::Duration::from_millis(750));
    click_trigger(controller, api, agent_ids, external, 7, "InitiallyHiddenTrigger", false)?;
    goto(api, agent_ids, sequence, 1)?;
    embedded_log("INTEGRATED144_ROUTE R2 pass native_complex=limited raster=static");
    Ok(())
}

fn run_r3(
    controller: &ControllerState,
    api: &Arc<ApplicationApi>,
    agent_ids: &[String],
    external: &mut ExternalInput,
    sequence: &mut u64,
) -> Result<(), String> {
    embedded_log("INTEGRATED144_ROUTE R3 begin");
    goto(api, agent_ids, sequence, 8)?;
    assign_chairman(api, external, agent_ids, sequence)?;
    exercise_media(controller, api, agent_ids, sequence, external, 8, "S8_VIDEO_AUTO", true)?;
    click_link(controller, api, agent_ids, external, 8, "S8_EXIT", 15)?;
    std::thread::sleep(std::time::Duration::from_millis(1200));
    if api.snapshot().playback.observed.as_ref().and_then(|position| position.slide) != Some(15) {
        return Err("media exit returned to the old slide".into());
    }
    click_link(controller, api, agent_ids, external, 15, "S15_lastslideviewed", 8)?;
    std::thread::sleep(std::time::Duration::from_millis(1200));
    external.request(api, "assert-media-stopped:8")?;
    click_link(controller, api, agent_ids, external, 8, "S8_EXIT", 15)?;
    for (slide, name, automatic, exit) in [
        (9, "S9_VIDEO_CLICK", false, "S9_EXIT"),
        (10, "S10_AUDIO_AUTO", true, "S10_EXIT"),
        (11, "S11_AUDIO_CLICK", false, "S11_EXIT"),
    ] {
        goto(api, agent_ids, sequence, slide)?;
        exercise_media(controller, api, agent_ids, sequence, external, slide, name, automatic)?;
        click_link(controller, api, agent_ids, external, slide, exit, 15)?;
    }
    if !agent_ids.is_empty()
        && api.snapshot().active_show.as_ref().and_then(|show| show.chairman_agent_id.as_deref()) != Some(native_id(agent_ids))
    {
        return Err("Operator media actions revoked Chairman".into());
    }
    revoke_chairman(api, agent_ids, sequence)?;
    click_link(controller, api, agent_ids, external, 15, "FINAL_HOME", 1)?;
    embedded_log("INTEGRATED144_ROUTE R3 pass audible_output=manual_pending");
    Ok(())
}

fn run_r4(
    controller: &ControllerState,
    api: &Arc<ApplicationApi>,
    agent_ids: &[String],
    external: &mut ExternalInput,
    sequence: &mut u64,
    generation: &str,
) -> Result<(), String> {
    embedded_log("INTEGRATED144_ROUTE R4 begin");
    goto(api, agent_ids, sequence, 1)?;
    click_link(controller, api, agent_ids, external, 1, "MENU_LINKS", 12)?;
    click_link(controller, api, agent_ids, external, 12, "TEXT_LINK", 13)?;
    click_link(controller, api, agent_ids, external, 13, "S13_previousslide", 12)?;
    click_link(controller, api, agent_ids, external, 12, "IMAGE_LINK", 1)?;
    click_link(controller, api, agent_ids, external, 1, "MENU_LINKS", 12)?;
    click_link(controller, api, agent_ids, external, 12, "GroupedLink", 15)?;
    click_link(controller, api, agent_ids, external, 15, "S15_lastslideviewed", 12)?;
    click_link(controller, api, agent_ids, external, 12, "TransparentLink", 14)?;
    click_link(controller, api, agent_ids, external, 14, "HIDDEN_RETURN", 1)?;
    if !smoke() {
        click_link(controller, api, agent_ids, external, 1, "MENU_LINKS", 12)?;
        click_link(controller, api, agent_ids, external, 12, "TEXT_LINK", 13)?;
        click_link(controller, api, agent_ids, external, 13, "S13_firstslide", 1)?;
        goto(api, agent_ids, sequence, 13)?;
        click_link(controller, api, agent_ids, external, 13, "S13_lastslide", 15)?;
        goto(api, agent_ids, sequence, 13)?;
        click_link(controller, api, agent_ids, external, 13, "S13_nextslide", 15)?;
    } else {
        goto(api, agent_ids, sequence, 15)?;
    }
    click_link(controller, api, agent_ids, external, 15, "FINAL_SELF", 15)?;
    let history = api.snapshot().playback.navigation_history.len();
    external.request(api, "click:15:EXTERNAL_HTTPS:cancel")?;
    std::thread::sleep(std::time::Duration::from_millis(500));
    if api.snapshot().playback.observed.as_ref().and_then(|position| position.slide) != Some(15)
        || api.snapshot().playback.navigation_history.len() != history
    {
        return Err("cancelled external HTTPS changed group navigation".into());
    }
    embedded_log("INTEGRATED144_EXTERNAL security=cancel shell_open=false broadcast=false");
    if !agent_ids.is_empty() {
        assign_chairman(api, external, agent_ids, sequence)?;
        goto(api, agent_ids, sequence, 1)?;
        shared_physical_action(api, agent_ids, native_id(agent_ids), generation, &external.ready, &external.done, 30, "hyperlink", 3, None)?;
        let native_click = api.snapshot().participation.agents.iter()
            .find(|agent| agent.agent_id == native_id(agent_ids))
            .and_then(|agent| agent.current_position.as_ref())
            .and_then(|position| position.click);
        embedded_log(&format!("INTEGRATED144_CHAIRMAN_LINK slide=3 native_click={native_click:?} phase_inferred=false replay=false"));
        if api.snapshot().active_show.as_ref().and_then(|show| show.chairman_agent_id.as_deref()) != Some(native_id(agent_ids)) {
            return Err("Native Chairman hyperlink revoked authority".into());
        }
        goto(api, agent_ids, sequence, 1)?;
        revoke_chairman(api, agent_ids, sequence)?;
    }
    embedded_log("INTEGRATED144_ROUTE R4 pass");
    Ok(())
}

fn set_participation(
    api: &Arc<ApplicationApi>,
    agent_ids: &[String],
    sequence: &mut u64,
    agent_id: &str,
    enabled: bool,
    slide: u32,
) -> Result<(), String> {
    embedded_submit(api, UserCommand::SetAgentShowEnabled { agent_id: agent_id.into(), enabled }, sequence)?;
    embedded_wait(api, |snapshot| {
        snapshot.participation.agents.iter().any(|agent| agent.agent_id == agent_id && agent.show_enabled == enabled)
            && snapshot.active_show.as_ref().is_some_and(|show| show.participants.contains_key(agent_id) == enabled)
    }, "integrated per-Agent participation")?;
    if enabled {
        embedded_submit(api, UserCommand::RestoreDevice { agent_id: agent_id.into() }, sequence)?;
        embedded_wait(api, |snapshot| {
            snapshot.participation.agents.iter().any(|agent| {
                agent.agent_id == agent_id && agent.showing && agent.current_slide == Some(slide) && !agent.pending
            })
        }, "integrated per-Agent RestoreDevice")?;
    } else if api.snapshot().participation.agents.iter().any(|agent| agent.agent_id == agent_id && agent.showing) {
        return Err(format!("disabled Agent {agent_id} is still showing"));
    }
    if enabled {
        let expected_mode = if agent_id == native_id(agent_ids) { DisplayModeDto::Native } else { DisplayModeDto::Raster };
        let actual_mode = api.snapshot().participation.agents.iter()
            .find(|agent| agent.agent_id == agent_id)
            .and_then(|agent| agent.actual_display_mode.clone());
        if actual_mode.as_ref() != Some(&expected_mode) {
            return Err(format!("rejoined Agent {agent_id} mode={actual_mode:?} expected={expected_mode:?}"));
        }
    }
    embedded_log(&format!("INTEGRATED144_PARTICIPATION agent={agent_id} enabled={enabled} slide={slide} isolated=true"));
    let _ = agent_ids;
    Ok(())
}

fn run_r5(
    controller: &ControllerState,
    api: &Arc<ApplicationApi>,
    agent_ids: &[String],
    material_id: &JsId,
    external: &mut ExternalInput,
    sequence: &mut u64,
    current_generation: &mut String,
) -> Result<(), String> {
    embedded_log("INTEGRATED144_ROUTE R5 begin");
    if !agent_ids.is_empty() {
        goto(api, agent_ids, sequence, 3)?;
        let raster = agent_ids[1].clone();
        set_participation(api, agent_ids, sequence, &raster, false, 3)?;
        navigate(controller, api, &[agent_ids[0].clone()], sequence, UserCommand::Next, 3, Some(1), "r5-raster-disabled-next")?;
        set_participation(api, agent_ids, sequence, &raster, true, 3)?;
        wait_group(api, agent_ids, 3, None, "Raster rejoin current animation slide")?;
        if !smoke() {
            goto(api, agent_ids, sequence, 5)?;
            let native = agent_ids[0].clone();
            set_participation(api, agent_ids, sequence, &native, false, 5)?;
            click_trigger(controller, api, &[], external, 5, "TriggerA", false)?;
            if api.snapshot().playback.last_navigation.as_ref().is_some_and(|navigation| navigation.native_action_count != 0) {
                return Err("disabled Native Agent received a trigger action".into());
            }
            set_participation(api, agent_ids, sequence, &native, true, 5)?;
            wait_group(api, agent_ids, 5, None, "Native rejoin current trigger slide")?;
        }
        external.request(api, "native-stop")?;
        let native = agent_ids[0].clone();
        embedded_wait(api, |snapshot| {
            snapshot.participation.agents.iter().any(|agent| agent.agent_id == native && !agent.connected)
        }, "integrated Native offline")?;
        embedded_submit(api, UserCommand::GoToSlide { slide: 8 }, sequence)?;
        wait_group(api, &[agent_ids[1].clone()], 8, None, "OOXML/Raster target while Native offline")?;
        let history = api.snapshot().playback.navigation_history.len();
        let generation_before = api.snapshot().playback.engine_generation.to_string();
        external.request(api, "native-start")?;
        embedded_wait(api, |snapshot| {
            snapshot.participation.agents.iter().any(|agent| agent.agent_id == native && agent.connected && agent.authorized)
                && snapshot.materials.items.first().is_some_and(|material| {
                    material.agents.get(&native).is_some_and(|readiness| readiness.ready)
                })
        }, "integrated Native restart readiness")?;
        embedded_submit(api, UserCommand::RestoreDevice { agent_id: native.clone() }, sequence)?;
        embedded_wait(api, |snapshot| {
            snapshot.participation.agents.iter().any(|agent| {
                agent.agent_id == native && agent.showing && agent.current_slide == Some(8) && !agent.pending
            })
        }, "integrated Native RestoreDevice media slide")?;
        embedded_submit(api, UserCommand::RestoreAll, sequence)?;
        wait_group(api, agent_ids, 8, None, "integrated RestoreAll media slide")?;
        if api.snapshot().playback.engine_generation.to_string() != generation_before
            || api.snapshot().playback.navigation_history.len() != history
        {
            return Err("media recovery recreated OOXML or replayed old interactive actions".into());
        }
        external.request(api, "assert-recovery")?;
        embedded_log("INTEGRATED144_RECOVERY native_restart=true restore_device=8 restore_all=8 stale_replay=false playhead=unknown");
    }
    goto(api, agent_ids, sequence, 1)?;
    navigate(controller, api, agent_ids, sequence, UserCommand::Next, 2, Some(0), "r5-clean-close-setup")?;
    *current_generation = close_reopen(controller, api, agent_ids, material_id, sequence, "r5-clean")?;
    if !smoke() {
        goto(api, agent_ids, sequence, 5)?;
        click_trigger(controller, api, agent_ids, external, 5, "TriggerA", true)?;
        *current_generation = close_reopen(controller, api, agent_ids, material_id, sequence, "r5-interactive")?;
    }
    goto(api, agent_ids, sequence, 8)?;
    let (player, identity) = media_identity(controller, 8)?;
    std::thread::sleep(std::time::Duration::from_millis(1000));
    embedded_media_action(controller, api, &player, &identity, MediaControlDto::Pause, "r5-media-pause-before-close")?;
    embedded_media_action(controller, api, &player, &identity, MediaControlDto::Resume, "r5-media-resume-before-close")?;
    embedded_log("INTEGRATED144_ROUTE R5 pass final_close_during_media=true");
    Ok(())
}

pub(super) fn run(
    controller: &ControllerState,
    api: &Arc<ApplicationApi>,
    material_id: &JsId,
    agent_ids: &[String],
    generation: &str,
    sequence: &mut u64,
) -> Result<String, String> {
    let mut external = ExternalInput::new()?;
    let mut current_generation = generation.to_string();
    embedded_log(&format!(
        "INTEGRATED144_BEGIN routes={} agents={} smoke={}",
        std::env::var("PRESENTATOR_PROBE_INTEGRATED_ROUTES").unwrap_or_else(|_| "R0,R1,R2,R3,R4,R5".into()),
        agent_ids.len(),
        smoke()
    ));
    if route("R0") {
        run_r0(controller, api, agent_ids, &current_generation, sequence)?;
    }
    if route("R1") {
        run_r1(controller, api, agent_ids, &mut external, sequence)?;
    }
    if route("R2") {
        run_r2(controller, api, agent_ids, material_id, &mut external, sequence, &mut current_generation)?;
    }
    if route("R3") {
        run_r3(controller, api, agent_ids, &mut external, sequence)?;
    }
    if route("R4") {
        run_r4(controller, api, agent_ids, &mut external, sequence, &current_generation)?;
    }
    if route("R5") {
        run_r5(controller, api, agent_ids, material_id, &mut external, sequence, &mut current_generation)?;
    }
    embedded_log(&format!("INTEGRATED144_END generation={current_generation} completed_routes={}", std::env::var("PRESENTATOR_PROBE_INTEGRATED_ROUTES").unwrap_or_else(|_| "R0,R1,R2,R3,R4,R5".into())));
    Ok(current_generation)
}
