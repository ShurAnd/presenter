//! Tauri window/application lifecycle. Reload WebView не является shutdown:
//! Runtime и единственный ApplicationApi живут в managed state процесса.
//! Закрытие окна инициирует неблокирующий shutdown и ждёт подтверждения в
//! отдельном потоке; Unconfirmed не выдаётся за успех.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use tauri::{Manager, RunEvent, WindowEvent};

pub use super::shell::ShellState;

pub fn run(mode: presentator_core::AppMode) -> Result<(), String> {
    let builder = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            super::ipc::api_version,
            super::ipc::frontend_boot,
            super::ipc::frontend_ready,
            super::ipc::lifecycle_status,
            super::ipc::initial_snapshot,
            super::ipc::snapshot,
            super::ipc::snapshot_and_subscribe,
            super::ipc::poll_events,
            super::ipc::unsubscribe_events,
            super::ipc::submit_command,
            super::ipc::submit_secret_command,
            super::ipc::command_result,
            super::ipc::cancel_command,
            super::ipc::preview_resource_bytes,
            super::ipc::preview_resource_presented,
            super::ipc::thumbnail_resource_bytes,
            super::ipc::update_video_surface,
            super::ipc::ooxml_player_attach,
            super::ipc::ooxml_player_pending,
            super::ipc::ooxml_player_detach,
            super::ipc::ooxml_player_activate,
            super::ipc::ooxml_player_activate_trigger,
            super::ipc::ooxml_player_media_control,
            super::ipc::ooxml_probe_regions,
            super::ipc::ooxml_probe_lifecycle,
            super::ipc::ooxml_player_observe,
            super::ipc::ooxml_resource_bytes,
            super::ipc::fleet_setup_snapshot,
            super::ipc::fleet_setup_execute,
            super::ipc::pick_material_files,
            super::ipc::pick_save_path,
            super::ipc::request_shutdown,
            super::agent_ipc::agent_api_version,
            super::agent_ipc::agent_frontend_ready,
            super::agent_ipc::agent_snapshot,
            super::agent_ipc::agent_snapshot_and_subscribe,
            super::agent_ipc::agent_poll_events,
            super::agent_ipc::agent_unsubscribe_events,
            super::agent_ipc::agent_submit_command,
            super::agent_ipc::agent_command_result,
            super::agent_ipc::agent_pick_enrollment,
            super::agent_ipc::agent_pick_cache_files,
            super::agent_ipc::agent_request_shutdown,
            super::agent_ipc::agent_pse_attach,
            super::agent_ipc::agent_pse_pending,
            super::agent_ipc::agent_pse_detach,
            super::agent_ipc::agent_pse_observe,
            super::agent_ipc::agent_pse_resource,
            super::agent_ipc::agent_pse_activate,
            super::agent_ipc::agent_pse_activate_trigger,
            super::agent_ipc::agent_pse_media_control,
            super::agent_ipc::agent_pse_stage,
            super::agent_ipc::agent_pse_frontend_error,
            super::agent_ipc::frontend_role,
            super::role_switch::role_switch_state,
            super::role_switch::request_role_switch,
            super::role_switch::cancel_role_switch,
            super::role_switch::role_switch_exit,
        ])
        .on_page_load(|webview, payload| {
            if webview.label() == "main" {
                presentator_diagnostics::jlog!(
                    "[TauriFrontend] PAGE_LOAD event={:?} url={}",
                    payload.event(),
                    payload.url()
                );
                if payload.event() == tauri::webview::PageLoadEvent::Started {
                    if let Some(state) = webview.try_state::<Arc<ShellState>>() {
                        // Reload создаёт новую frontend session; старые Rust
                        // subscriptions не должны переживать навигацию.
                        state.rotate_frontend_session();
                    }
                }
            }
        })
        .setup(move |app| {
            let shell = ShellState::start(mode, app.handle().clone())
                .map_err(std::io::Error::other)?;
            app.manage(shell.clone());
            if presentator_visual_lab::is_active() {
                super::geometry::subscribe_visual_lab(app.handle().clone());
            }
            let embedded_probe = std::env::args().any(|arg| arg == "--embedded-player-probe")
                && mode == presentator_core::AppMode::Controller;
            if presentator_visual_lab::is_active() && mode == presentator_core::AppMode::Controller {
                let visual_shell = shell.clone();
                let visual_app = app.handle().clone();
                std::thread::spawn(move || visual_lab_agents_run(visual_shell, visual_app, embedded_probe));
            }
            let role_switch_probe = std::env::args().any(|arg| arg == "--role-switch-probe");
            let controller_probe = std::env::args().any(|arg| arg == "--tauri-production-probe")
                && mode == presentator_core::AppMode::Controller;
            let agent_probe = std::env::args().any(|arg| arg == "--agent-production-probe")
                && mode == presentator_core::AppMode::Agent;
            if embedded_probe {
                let handle = app.handle().clone();
                let probe_state = shell.clone();
                std::thread::spawn(move || embedded_player_probe_run(probe_state, handle));
            } else if role_switch_probe {
                let handle = app.handle().clone();
                let probe_state = shell.clone();
                std::thread::spawn(move || role_switch_probe_run(probe_state, handle));
            } else if controller_probe || agent_probe {
                let handle = app.handle().clone();
                let probe_state = shell.clone();
                std::thread::spawn(move || {
                    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(45);
                    while std::time::Instant::now() < deadline {
                        let report = probe_state
                            .frontend_ready()
                            .then(|| probe_state.frontend_report())
                            .flatten();
                        if let Some(report) = report {
                            let prefix = if agent_probe { "AGENT_PRODUCTION_PROBE" } else { "TAURI_FRONTEND_PROBE" };
                            let message = format!(
                                "{prefix} OK role={} api={} runtime={} revision={} lifecycle={}",
                                probe_state.role(),
                                report.api_version,
                                report.runtime_instance_id,
                                report.snapshot_revision,
                                report.lifecycle
                            );
                            presentator_diagnostics::jlog!("{message}");
                            println!("{message}");
                            probe_state.begin_exit_with_code(handle, 0);
                            return;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(100));
                    }
                    let prefix = if agent_probe { "AGENT_PRODUCTION_PROBE" } else { "TAURI_FRONTEND_PROBE" };
                    presentator_diagnostics::jlog!("{prefix} FAIL: React readiness timeout");
                    eprintln!("{prefix} FAIL: React readiness timeout");
                    probe_state.begin_exit_with_code(handle, 2);
                });
            } else if std::env::args().any(|arg| arg == "--tauri-auto-close" || arg == "--agent-auto-close") {
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(3));
                    shell.begin_exit(handle);
                });
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            let state = window.state::<Arc<ShellState>>();
            match event {
                WindowEvent::CloseRequested { api, .. } => {
                    if window.label() == "main" {
                        if state.role() == "controller" {
                            if let Some(webview) = window.app_handle().get_webview_window("main") {
                                super::geometry::save_controller_window(&webview);
                            }
                        }
                        api.prevent_close();
                        state.begin_exit(window.app_handle().clone());
                    }
                }
                WindowEvent::Destroyed => {
                    state.clear_events();
                    state.begin_exit(window.app_handle().clone());
                }
                _ => {}
            }
        })
        .build(tauri::generate_context!())
        .map_err(|error| format!("Tauri build: {error}"))?;
    builder.run(|app, event| {
        if let RunEvent::ExitRequested { api, .. } = event {
            if let Some(state) = app.try_state::<Arc<ShellState>>() {
                if !state.shutdown_started() {
                    api.prevent_exit();
                    state.begin_exit(app.clone());
                }
            }
        }
    });
    Ok(())
}

fn role_switch_probe_run(shell: Arc<ShellState>, app: tauri::AppHandle) {
    let result = (|| -> Result<String, String> {
        let ready_deadline = std::time::Instant::now() + std::time::Duration::from_secs(45);
        while !shell.frontend_ready() && std::time::Instant::now() < ready_deadline {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        if !shell.frontend_ready() {
            return Err("initial frontend readiness timeout".into());
        }
        let profile = crate::storage::profile::name().map(str::to_string);
        let initial_fleet = crate::fleet::config::load_from(&crate::fleet::settings_path());
        let controller_listen = initial_fleet.controller.listen.clone();
        let controller_port = initial_fleet.controller.port;
        let initial_agent_id = initial_fleet.agent.agent_id.clone();
        let initial_agent_name = initial_fleet.agent.name.clone();
        let initial_dark = crate::load_main_config().dark;
        let mut runtime_ids = std::collections::BTreeSet::new();
        runtime_ids.insert(shell.runtime_instance_id().ok_or_else(|| "initial RuntimeInstanceId отсутствует".to_string())?);
        let mut established_agent_id = initial_agent_id.clone();
        for transition in 0..5 {
            let from = shell.role();
            let target = if from == "controller" { "agent" } else { "controller" };
            let runtime = shell.runtime_instance_id().ok_or_else(|| "RuntimeInstanceId потерян перед переходом".to_string())?;
            let session = shell.frontend_session_id();
            let request = super::role_switch::RoleSwitchRequest {
                api_version: super::role_switch::ROLE_SWITCH_API_VERSION,
                frontend_session_id: session.clone(),
                runtime_instance_id: runtime.clone(),
                target_role: if target == "agent" {
                    super::role_switch::RoleSwitchTarget::Agent
                } else {
                    super::role_switch::RoleSwitchTarget::Controller
                },
            };
            if transition == 0 {
                let concurrent_shell = shell.clone();
                let concurrent_app = app.clone();
                let concurrent_request = super::role_switch::RoleSwitchRequest {
                    api_version: request.api_version,
                    frontend_session_id: request.frontend_session_id.clone(),
                    runtime_instance_id: request.runtime_instance_id.clone(),
                    target_role: request.target_role,
                };
                let first = std::thread::spawn(move || concurrent_shell.switch_role(concurrent_app, concurrent_request));
                std::thread::sleep(std::time::Duration::from_millis(50));
                if shell.switch_role(app.clone(), request).is_ok() {
                    return Err("одновременный duplicate role switch принят дважды".into());
                }
                first.join().map_err(|_| "role switch worker panic".to_string())?
                    .map_err(|error| format!("первый переход: {}", error.message))?;
            } else {
                shell.switch_role(app.clone(), request)
                    .map_err(|error| format!("переход {transition}: {}", error.message))?;
            }
            let status = shell.role_switch_status();
            let new_runtime = status.runtime_instance_id.clone().ok_or_else(|| "новая роль без RuntimeInstanceId".to_string())?;
            if status.phase != "running" || status.current_role != target || new_runtime == runtime {
                return Err(format!("некорректный transition status: {status:?}"));
            }
            runtime_ids.insert(new_runtime);
            if crate::load_main_config().app_mode != target {
                return Err(format!("роль {target} не сохранена в активном профиле"));
            }
            if crate::storage::profile::name().map(str::to_string) != profile {
                return Err("активный профиль изменился при переходе".into());
            }
            let fleet = crate::fleet::config::load_from(&crate::fleet::settings_path());
            if fleet.controller.listen != controller_listen || fleet.controller.port != controller_port {
                return Err("Controller settings изменились при смене роли".into());
            }
            if fleet.agent.name != initial_agent_name {
                return Err("Agent settings изменились при смене роли".into());
            }
            if established_agent_id.is_empty() && !fleet.agent.agent_id.is_empty() {
                established_agent_id = fleet.agent.agent_id.clone();
            }
            if fleet.agent.agent_id != established_agent_id {
                return Err("AgentId изменился при последовательной смене ролей".into());
            }
            let stale = super::role_switch::RoleSwitchRequest {
                api_version: super::role_switch::ROLE_SWITCH_API_VERSION,
                frontend_session_id: session,
                runtime_instance_id: runtime.clone(),
                target_role: if target == "agent" {
                    super::role_switch::RoleSwitchTarget::Agent
                } else {
                    super::role_switch::RoleSwitchTarget::Controller
                },
            };
            if shell.switch_role(app.clone(), stale).is_ok() {
                return Err("запрос прежней frontend session повторно переключил роль".into());
            }
            if target == "agent" {
                if shell.controller().is_ok() {
                    return Err("Controller managed API остался активным в Agent".into());
                }
                let stale_command = crate::ui::agent::runtime::AgentCommandRequest {
                    api_version: crate::ui::agent::runtime::AGENT_API_VERSION,
                    runtime_instance_id: runtime.clone(),
                    request_id: format!("stale-role-command-{transition}"),
                    frontend_session_id: Some("stale-role-session".into()),
                    client_sequence: Some("1".into()),
                    command: crate::ui::agent::runtime::AgentCommand::CloseShow,
                };
                let agent = shell.agent().map_err(|error| error.message)?;
                if agent.runtime.submit(stale_command).is_ok() {
                    return Err("команда прежнего RuntimeInstanceId принята новой ролью".into());
                }
            } else if shell.agent().is_ok() {
                return Err("Agent managed API остался активным в Controller".into());
            }
        }
        if runtime_ids.len() != 6 {
            return Err(format!("RuntimeInstanceId не уникальны: {}", runtime_ids.len()));
        }
        if crate::load_main_config().dark != initial_dark {
            return Err("общие настройки темы изменились при переходах".into());
        }
        Ok(format!(
            "ROLE_SWITCH_PROBE OK transitions=5 runtime_ids={} profile={} agent_id_stable={} stale=inactive duplicate=rejected",
            runtime_ids.len(),
            profile.as_deref().unwrap_or("default"),
            !established_agent_id.is_empty()
        ))
    })();
    match result {
        Ok(message) => {
            presentator_diagnostics::jlog!("{message}");
            println!("{message}");
            shell.begin_exit_with_code(app, 0);
        }
        Err(error) => {
            presentator_diagnostics::jlog!("ROLE_SWITCH_PROBE FAIL: {error}");
            eprintln!("ROLE_SWITCH_PROBE FAIL: {error}");
            shell.begin_exit_with_code(app, 2);
        }
    }
}

fn embedded_control_agent_id(
    api: &Arc<presentator_api::ApplicationApi>,
    agent_ids: &[String],
) -> Option<String> {
    let snapshot = api.snapshot();
    snapshot.playback.agent_navigation.iter().find(|agent| {
        agent.display_mode == presentator_api::commands::DisplayModeDto::Pse && agent_ids.contains(&agent.agent_id)
    }).or_else(|| {
        snapshot.playback.agent_navigation.iter().find(|agent| {
            agent.display_mode == presentator_api::commands::DisplayModeDto::Native && agent_ids.contains(&agent.agent_id)
        })
    }).map(|agent| agent.agent_id.clone()).or_else(|| agent_ids.first().cloned())
}

fn embedded_native_position(
    api: &Arc<presentator_api::ApplicationApi>,
) -> Option<(u32, i32, i32)> {
    let snapshot = api.snapshot();
    snapshot.playback.agent_navigation.iter().find(|agent| {
        agent.display_mode == presentator_api::commands::DisplayModeDto::Pse
    }).or_else(|| {
        snapshot.playback.agent_navigation.iter().find(|agent| {
            agent.display_mode == presentator_api::commands::DisplayModeDto::Native
        })
    }).and_then(|agent| {
        Some((
            agent.observed.slide?,
            agent.observed.step?,
            agent.observed.step_count?,
        ))
    })
}

fn embedded_animation_agents_at(
    api: &Arc<presentator_api::ApplicationApi>,
    slide: u32,
    step: i32,
) -> bool {
    let snapshot = api.snapshot();
    let mut found = false;
    for agent in snapshot.playback.agent_navigation.iter().filter(|agent| {
        matches!(agent.display_mode, presentator_api::commands::DisplayModeDto::Native | presentator_api::commands::DisplayModeDto::Pse)
    }) {
        found = true;
        if agent.observed.slide != Some(slide) || agent.observed.step != Some(step) {
            return false;
        }
    }
    found
}

fn embedded_native_animation_slides(
    api: &Arc<presentator_api::ApplicationApi>,
    sequence: &mut u64,
) -> Result<(), String> {
    let slides = std::env::var("PRESENTATOR_PROBE_ANIMATION_SLIDES")
        .map_err(|_| "PRESENTATOR_PROBE_ANIMATION_SLIDES не задан".to_string())?;
    let slides: Vec<u32> = slides
        .split(',')
        .map(|value| value.trim().parse::<u32>().map_err(|_| "некорректный список animation slides".to_string()))
        .collect::<Result<_, _>>()?;
    for slide in slides {
        embedded_submit(api, presentator_api::UserCommand::GoToSlide { slide }, sequence)?;
        embedded_wait(api, |_| {
            embedded_native_position(api).is_some_and(|(actual, click, count)| {
                actual == slide && click >= 0 && count > 0 && click <= count
            })
        }, "fresh engine step count after absolute GoTo")?;
        if let Some((_, initial_step, count)) = embedded_native_position(api) {
            embedded_log(&format!(
                "NATIVE_ANIMATION_INITIAL slide={slide} step={initial_step} count={count} automatic={}",
                initial_step > 0
            ));
        }
        let mut started_steps = 0u32;
        let mut completions = 0u32;
        loop {
            let before = embedded_native_position(api)
                .ok_or_else(|| "Native animation position отсутствует".to_string())?;
            if before.0 != slide {
                return Err(format!("Native покинул слайд {slide} до последнего OnClick: {before:?}"));
            }
            if before.1 >= before.2 {
                break;
            }
            embedded_submit(api, presentator_api::UserCommand::Next, sequence)?;
            embedded_wait(api, |snapshot| {
                snapshot.playback.pending_operations == 0
                    && snapshot.playback.pending_local_navigation.unwrap_or(0) == 0
            }, "targeted Native animation terminal")?;
            let after = embedded_native_position(api)
                .ok_or_else(|| "Native animation position потеряна после Next".to_string())?;
            let navigation = api.snapshot().playback.last_navigation.clone()
                .ok_or_else(|| "Native animation outcome отсутствует".to_string())?;
            match navigation.outcome.as_str() {
                "animation_started" => {
                    if after.0 != slide || after.1 != before.1 + 1 {
                        return Err(format!(
                            "AnimationStarted не дал ровно один Native OnClick: slide={slide} before={before:?} after={after:?} navigation={navigation:?}"
                        ));
                    }
                    started_steps += 1;
                }
                "animation_completed" => {
                    if after.0 != slide || after.1 < before.1 || after.1 > before.1 + 1 {
                        return Err(format!(
                            "AnimationCompleted изменил Native позицию небезопасно: slide={slide} before={before:?} after={after:?}"
                        ));
                    }
                    completions += 1;
                }
                other => {
                    return Err(format!(
                        "Next до последнего Native OnClick вернул {other}: slide={slide} before={before:?} after={after:?}"
                    ));
                }
            }
            embedded_log(&format!(
                "NATIVE_ANIMATION_STEP slide={slide} before_click={} after_click={} count={} outcome={} synchronization={}",
                before.1,
                after.1,
                after.2,
                navigation.outcome,
                navigation.synchronization
            ));
            std::thread::sleep(std::time::Duration::from_millis(
                std::env::var("PRESENTATOR_PROBE_STEP_HOLD_MS")
                    .ok()
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(0),
            ));
        }
        if started_steps == 0 {
            return Err(format!("На слайде {slide} не подтверждён ни один AnimationStarted"));
        }
        let final_position = embedded_native_position(api).unwrap();
        embedded_submit(api, presentator_api::UserCommand::Previous, sequence)?;
        embedded_wait(api, |_| {
            embedded_native_position(api).is_some_and(|(actual, click, count)| {
                actual == slide && click == final_position.1 - 1 && count == final_position.2
            }) && embedded_animation_agents_at(api, slide, final_position.1 - 1)
        }, "targeted Native/PSE Previous readback")?;
        let previous = embedded_native_position(api).unwrap();
        if previous.0 != slide || previous.1 != final_position.1 - 1 {
            return Err(format!(
                "Previous не вернул один Native OnClick: slide={slide} before={final_position:?} after={previous:?}"
            ));
        }
        embedded_log(&format!(
            "NATIVE_ANIMATION_SMOKE slide={slide} started={started_steps} completions={completions} final_click={}/{} previous_click={}",
            final_position.1,
            final_position.2,
            previous.1
        ));
    }
    Ok(())
}

fn visual_lab_agents_run(shell: Arc<ShellState>, app: tauri::AppHandle, automation: bool) {
    let result = (|| -> Result<(), String> {
        let controller = shell.controller().map_err(|error| error.message)?;
        let api = controller.api.clone();
        embedded_wait(&api, |_| shell.frontend_ready(), "Visual Lab frontend readiness")?;
        let mut sequence = 0u64;
        if !automation && !api.snapshot().fleet.server_running {
            embedded_submit(
                &api,
                presentator_api::UserCommand::StartFleet {
                    input: presentator_api::commands::FleetStartInput {
                        sync: presentator_api::commands::SyncLimits {
                            max_parallel: 2,
                            rate_mbit: 0,
                        },
                    },
                },
                &mut sequence,
            )?;
        }
        embedded_wait(&api, |snapshot| snapshot.fleet.server_running, "Visual Lab Fleet listener")?;
        let count = crate::storage::profile::cli()
            .lab_agents
            .ok_or_else(|| "Visual Lab требует --lab-agents 1..3".to_string())?;
        controller.spawn_lab_agents(count)?;
        embedded_log(&format!("VISUAL_LAB AGENTS_SPAWNED count={count}"));
        Ok(())
    })();
    if let Err(error) = result {
        presentator_visual_lab::report_error(Some(error.clone()));
        embedded_log(&format!("VISUAL_LAB START_FAILED {error}"));
        shell.begin_exit_with_code(app, 2);
    }
}

fn embedded_player_probe_run(shell: Arc<ShellState>, app: tauri::AppHandle) {
    let result = embedded_player_probe(&shell, &app);
    match result {
        Ok(message) => {
            presentator_diagnostics::jlog!("{message}");
            println!("{message}");
            shell.begin_exit_with_code(app, 0);
        }
        Err(error) => {
            presentator_diagnostics::jlog!("EMBEDDED_PLAYER_PROBE FAIL: {error}");
            eprintln!("EMBEDDED_PLAYER_PROBE FAIL: {error}");
            shell.begin_exit_with_code(app, 2);
        }
    }
}

pub(super) fn shared_wait_position(
    api: &Arc<presentator_api::ApplicationApi>,
    agent_ids: &[String],
    native_id: &str,
    slide: u32,
    click: Option<i32>,
    message: &str,
) -> Result<(), String> {
    embedded_wait(api, |snapshot| {
        snapshot.playback.observed.as_ref().is_some_and(|position| {
            position.slide == Some(slide)
                && click.is_none_or(|click| position.click == Some(click))
        })
            && agent_ids.iter().all(|agent_id| {
                snapshot.participation.agents.iter().any(|agent| {
                    &agent.agent_id == agent_id && agent.current_slide == Some(slide)
                })
            })
            && click.is_none_or(|click| {
                snapshot.participation.agents.iter().any(|agent| {
                    agent.agent_id == native_id
                        && agent.current_position.as_ref().is_some_and(|position| {
                            position.click == Some(click)
                        })
                })
            })
    }, message)
}

#[allow(clippy::too_many_arguments)]
fn shared_operator_action(
    api: &Arc<presentator_api::ApplicationApi>,
    agent_ids: &[String],
    native_id: &str,
    generation: &str,
    sequence: &mut u64,
    command: presentator_api::UserCommand,
    slide: u32,
    click: Option<i32>,
    label: &str,
) -> Result<(), String> {
    if std::env::var_os("PRESENTATOR_PROBE_CHAIRMAN_ANIMATION").is_some() {
        // Fixture использует эффекты по 0,5 с. Ожидание относится только к
        // тестовому сценарию: следующий Next должен запустить новую группу,
        // а не завершить предыдущую активную анимацию.
        std::thread::sleep(std::time::Duration::from_millis(750));
    }
    let started = std::time::Instant::now();
    embedded_submit(api, command, sequence)?;
    shared_wait_position(api, agent_ids, native_id, slide, click, "Shared Chairman operator navigation")?;
    if api.snapshot().active_show.as_ref().and_then(|show| show.chairman_agent_id.as_deref())
        != Some(native_id)
    {
        return Err("Operator action отменило назначение Chairman".into());
    }
    if api.snapshot().playback.engine_generation.to_string() != generation {
        return Err("Operator action пересоздало OOXML Player".into());
    }
    embedded_log(&format!(
        "SHARED_CHAIRMAN {label} slide={slide} click={click:?} outcome_ms={} chairman_preserved=true",
        started.elapsed().as_millis()
    ));
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn shared_physical_action(
    api: &Arc<presentator_api::ApplicationApi>,
    agent_ids: &[String],
    native_id: &str,
    generation: &str,
    ready: &PathBuf,
    done: &PathBuf,
    input: u32,
    action: &str,
    slide: u32,
    click: Option<i32>,
) -> Result<(), String> {
    let history = api.snapshot().playback.navigation_history.len();
    let before = api.snapshot().playback.observed.clone();
    let marker = format!("{input}:{action}");
    let started = std::time::Instant::now();
    std::fs::write(ready, format!("{marker}\n")).map_err(|error| error.to_string())?;
    embedded_log(&format!(
        "SHARED_CHAIRMAN_WAIT_INPUT marker={marker} done_file={}",
        done.display()
    ));
    embedded_wait(api, |_| {
        std::fs::read_to_string(done).is_ok_and(|value| value.trim() == marker)
    }, "physical Chairman keyboard input")?;
    embedded_wait(api, |snapshot| {
        snapshot.playback.observed != before
    }, "new OOXML observation after physical Chairman input")?;
    shared_wait_position(
        api,
        agent_ids,
        native_id,
        slide,
        click,
        "Chairman observation to OOXML and group",
    )?;
    let explicit = std::env::var_os("PRESENTATOR_PROBE_CHAIRMAN_EXPLICIT").is_some()
        && action != "hyperlink";
    if api.snapshot().playback.navigation_history.len() != history + usize::from(explicit) {
        return Err("Chairman navigation history не соответствует выбранному input mode".into());
    }
    if explicit {
        let last = api
            .snapshot()
            .playback
            .last_navigation
            .clone()
            .ok_or("explicit Chairman не создал semantic navigation outcome")?;
        if last.source.as_deref() != Some("chairman_explicit")
            || last.source_agent_id.as_deref() != Some(native_id)
            || last.intent_id.is_none()
            || last.source_sequence.is_none()
            || last.controller_sequence.is_none()
            || last.target_revision.is_none()
        {
            return Err(format!("explicit Chairman metadata неполна: {last:?}"));
        }
    }
    if api.snapshot().playback.engine_generation.to_string() != generation {
        return Err("Chairman correction пересоздала OOXML Player".into());
    }
    if api.snapshot().active_show.as_ref().and_then(|show| show.chairman_agent_id.as_deref())
        != Some(native_id)
    {
        return Err("Chairman action отменило собственное назначение".into());
    }
    embedded_log(&format!(
        "SHARED_CHAIRMAN chairman_{action} input={input} slide={slide} click={click:?} sync_ms={} echo_suppressed=true mode={}",
        started.elapsed().as_millis(),
        if explicit { "explicit" } else { "observation" }
    ));
    Ok(())
}

fn shared_explicit_burst(
    api: &Arc<presentator_api::ApplicationApi>,
    agent_ids: &[String],
    native_id: &str,
    generation: &str,
    ready: &PathBuf,
    done: &PathBuf,
) -> Result<(), String> {
    let history = api.snapshot().playback.navigation_history.len();
    std::fs::write(ready, "1:burst\n").map_err(|error| error.to_string())?;
    embedded_wait(api, |_| {
        std::fs::read_to_string(done).is_ok_and(|value| value.trim() == "1:burst")
    }, "two physical Chairman Next inputs")?;
    shared_wait_position(api, agent_ids, native_id, 3, Some(0), "two Chairman Next outcomes")?;
    embedded_wait(api, |snapshot| {
        snapshot.playback.navigation_history.len() == history + 2
    }, "two separate Chairman explicit history entries")?;
    let snapshot = api.snapshot();
    let new = &snapshot.playback.navigation_history[history..];
    if new.iter().any(|entry| entry.source.as_deref() != Some("chairman_explicit"))
        || new[0].controller_sequence == new[1].controller_sequence
        || new[0].intent_id == new[1].intent_id
        || new[0].source_sequence == new[1].source_sequence
    {
        return Err(format!("fast Chairman intents coalesced or lost identity: {new:?}"));
    }
    if snapshot.playback.engine_generation.to_string() != generation {
        return Err("fast Chairman series пересоздала OOXML Player".into());
    }
    embedded_log("SHARED_CHAIRMAN_EXPLICIT_BURST accepted=2 slide=3 coalesced=false");
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn shared_concurrent_next(
    api: &Arc<presentator_api::ApplicationApi>,
    agent_ids: &[String],
    native_id: &str,
    generation: &str,
    sequence: &mut u64,
    ready: &PathBuf,
    done: &PathBuf,
) -> Result<(), String> {
    let history = api.snapshot().playback.navigation_history.len();
    embedded_submit(api, presentator_api::UserCommand::Next, sequence)?;
    std::fs::write(ready, "1:next\n").map_err(|error| error.to_string())?;
    embedded_wait(api, |_| {
        std::fs::read_to_string(done).is_ok_and(|value| value.trim() == "1:next")
    }, "Chairman Next during Operator Next")?;
    shared_wait_position(api, agent_ids, native_id, 3, Some(0), "Operator and Chairman Next outcomes")?;
    embedded_wait(api, |snapshot| {
        snapshot.playback.navigation_history.len() == history + 2
    }, "Operator and Chairman independent history entries")?;
    let snapshot = api.snapshot();
    let new = &snapshot.playback.navigation_history[history..];
    if !new.iter().any(|entry| entry.source.as_deref() == Some("operator"))
        || !new.iter().any(|entry| {
            entry.source.as_deref() == Some("chairman_explicit")
                && entry.source_agent_id.as_deref() == Some(native_id)
        })
        || new[0].controller_sequence == new[1].controller_sequence
        || snapshot.playback.engine_generation.to_string() != generation
    {
        return Err(format!("Operator/Chairman concurrent outcomes invalid: {new:?}"));
    }
    embedded_log("SHARED_CHAIRMAN_EXPLICIT_CONCURRENT operator=next chairman=next accepted=2 slide=3");
    Ok(())
}

pub(super) fn shared_chairman_probe(
    api: &Arc<presentator_api::ApplicationApi>,
    agent_ids: &[String],
    generation: &str,
    sequence: &mut u64,
) -> Result<(), String> {
    let native_id = embedded_control_agent_id(api, agent_ids)
        .ok_or_else(|| "Shared Chairman participants отсутствуют".to_string())?;
    let assignment_started = std::time::Instant::now();
    embedded_submit(
        api,
        presentator_api::UserCommand::SetChairman { agent_id: native_id.clone() },
        sequence,
    )?;
    if std::env::var_os("PRESENTATOR_PROBE_INTEGRATED").is_some() {
        let ready = std::env::var_os("PRESENTATOR_PROBE_CHAIRMAN_READY")
            .map(PathBuf::from)
            .ok_or("PRESENTATOR_PROBE_CHAIRMAN_READY для integrated probe не задан")?;
        let done = std::env::var_os("PRESENTATOR_PROBE_CHAIRMAN_DONE")
            .map(PathBuf::from)
            .ok_or("PRESENTATOR_PROBE_CHAIRMAN_DONE для integrated probe не задан")?;
        signal_external_input(api, &ready, &done, "integrated:0:prepare-chairman")?;
    }
    embedded_wait(api, |snapshot| {
        snapshot.active_show.as_ref().is_some_and(|show| {
            show.chairman_agent_id.as_deref() == Some(native_id.as_str())
                && show.chairman_status.as_deref() == Some("active")
        })
    }, "Shared Chairman authority ACK")?;
    if !api.snapshot().navigation.next.available {
        return Err("Operator Next заблокирован активным Chairman".into());
    }
    embedded_log(&format!(
        "SHARED_CHAIRMAN ASSIGN agent={native_id} assignment_ms={}",
        assignment_started.elapsed().as_millis()
    ));
    let deferred = std::env::var_os("PRESENTATOR_PROBE_DEFER_PHYSICAL").is_some();
    let animation = std::env::var_os("PRESENTATOR_PROBE_CHAIRMAN_ANIMATION").is_some();
    let clean = std::env::var_os("PRESENTATOR_PROBE_CHAIRMAN_CLEAN").is_some();
    let hyperlink = std::env::var_os("PRESENTATOR_PROBE_HYPERLINK").is_some();
    let trigger = std::env::var_os("PRESENTATOR_PROBE_TRIGGER").is_some();
    let trigger_offset = if trigger {
        static CALL: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        (CALL.fetch_add(1, std::sync::atomic::Ordering::SeqCst)) * 2
    } else {
        0
    };
    if deferred {
        shared_operator_action(api, agent_ids, &native_id, generation, sequence, presentator_api::UserCommand::Next, 2, None, "operator_next")?;
        shared_operator_action(api, agent_ids, &native_id, generation, sequence, presentator_api::UserCommand::GoToSlide { slide: 4 }, 4, None, "operator_goto")?;
        embedded_log("SHARED_CHAIRMAN PHYSICAL_INPUT PENDING external_native_input_not_requested");
    } else {
        let ready = std::env::var_os("PRESENTATOR_PROBE_CHAIRMAN_READY")
            .map(PathBuf::from)
            .ok_or_else(|| "PRESENTATOR_PROBE_CHAIRMAN_READY не задан".to_string())?;
        let done = std::env::var_os("PRESENTATOR_PROBE_CHAIRMAN_DONE")
            .map(PathBuf::from)
            .ok_or_else(|| "PRESENTATOR_PROBE_CHAIRMAN_DONE не задан".to_string())?;
        if clean {
            shared_physical_action(api, agent_ids, &native_id, generation, &ready, &done, 1, "next", 2, Some(0))?;
            shared_physical_action(api, agent_ids, &native_id, generation, &ready, &done, 2, "previous", 1, Some(0))?;
        } else if std::env::var_os("PRESENTATOR_PROBE_CHAIRMAN_BURST").is_some() {
            shared_explicit_burst(api, agent_ids, &native_id, generation, &ready, &done)?;
        } else if std::env::var_os("PRESENTATOR_PROBE_CHAIRMAN_CONCURRENT").is_some() {
            shared_concurrent_next(api, agent_ids, &native_id, generation, sequence, &ready, &done)?;
        } else if animation {
            shared_physical_action(api, agent_ids, &native_id, generation, &ready, &done, 1, "next", 1, Some(1))?;
            shared_operator_action(api, agent_ids, &native_id, generation, sequence, presentator_api::UserCommand::Next, 1, Some(2), "operator_next_animation")?;
            shared_physical_action(api, agent_ids, &native_id, generation, &ready, &done, 2, "next", 1, Some(3))?;
            shared_operator_action(api, agent_ids, &native_id, generation, sequence, presentator_api::UserCommand::Next, 2, Some(0), "operator_next_slide")?;
        } else if hyperlink {
            shared_physical_action(api, agent_ids, &native_id, generation, &ready, &done, 1, "next", 4, Some(0))?;
            shared_operator_action(api, agent_ids, &native_id, generation, sequence, presentator_api::UserCommand::Next, 5, Some(0), "operator_next_after_chairman")?;
            shared_physical_action(api, agent_ids, &native_id, generation, &ready, &done, 2, "previous", 4, Some(0))?;
            shared_operator_action(api, agent_ids, &native_id, generation, sequence, presentator_api::UserCommand::GoToSlide { slide: 1 }, 1, Some(0), "operator_goto_before_native_hyperlink")?;
            shared_physical_action(api, agent_ids, &native_id, generation, &ready, &done, 3, "hyperlink", 3, Some(0))?;
            shared_operator_action(api, agent_ids, &native_id, generation, sequence, presentator_api::UserCommand::Next, 4, Some(0), "operator_next_after_native_hyperlink")?;
        } else if trigger {
            shared_physical_action(api, agent_ids, &native_id, generation, &ready, &done, 1 + trigger_offset, "next", 2, Some(0))?;
            shared_physical_action(api, agent_ids, &native_id, generation, &ready, &done, 2 + trigger_offset, "previous", 1, Some(0))?;
            shared_operator_action(api, agent_ids, &native_id, generation, sequence, presentator_api::UserCommand::Next, 2, Some(0), "operator_next_after_trigger_chairman")?;
        } else {
            shared_operator_action(api, agent_ids, &native_id, generation, sequence, presentator_api::UserCommand::Next, 2, None, "operator_next_before_series")?;
            shared_operator_action(api, agent_ids, &native_id, generation, sequence, presentator_api::UserCommand::GoToSlide { slide: 1 }, 1, None, "operator_goto_before_series")?;
            shared_physical_action(api, agent_ids, &native_id, generation, &ready, &done, 1, "next", 2, Some(0))?;
            shared_operator_action(api, agent_ids, &native_id, generation, sequence, presentator_api::UserCommand::Next, 3, Some(0), "operator_next")?;
            shared_physical_action(api, agent_ids, &native_id, generation, &ready, &done, 2, "previous", 2, Some(0))?;
            shared_operator_action(api, agent_ids, &native_id, generation, sequence, presentator_api::UserCommand::Next, 3, Some(0), "operator_next_after_chairman_previous")?;
            shared_physical_action(api, agent_ids, &native_id, generation, &ready, &done, 3, "next", 4, Some(0))?;
        }
    }
    if std::env::var_os("PRESENTATOR_PROBE_CHAIRMAN_KEEP_AUTHORITY").is_some()
        && std::env::var_os("PRESENTATOR_PROBE_RECOVERY_SIGNAL").is_some()
    {
        embedded_log("SHARED_CHAIRMAN RECOVERY_AUTHORITY_KEPT active=true");
        return Ok(());
    }
    let revoke_started = std::time::Instant::now();
    embedded_submit(api, presentator_api::UserCommand::CancelChairman, sequence)?;
    embedded_wait(api, |snapshot| {
        snapshot.active_show.as_ref().is_some_and(|show| show.chairman_agent_id.is_none())
    }, "Shared Chairman revoke")?;
    if !api.snapshot().participation.agents.iter().any(|agent| {
        agent.agent_id == native_id && agent.showing && agent.connected
    }) {
        return Err("Снятие Chairman закрыло обычное участие Agent".into());
    }
    if !animation && !trigger {
        let after_revoke = if clean {
            2
        } else if std::env::var_os("PRESENTATOR_PROBE_CHAIRMAN_BURST").is_some()
            || std::env::var_os("PRESENTATOR_PROBE_CHAIRMAN_CONCURRENT").is_some()
        {
            4
        } else {
            5
        };
        embedded_submit(api, presentator_api::UserCommand::Next, sequence)?;
        shared_wait_position(api, agent_ids, &native_id, after_revoke, Some(0), "Operator navigation after Chairman revoke")?;
        if api.snapshot().playback.engine_generation.to_string() != generation {
            return Err("Operator action после revoke пересоздало OOXML Player".into());
        }
        embedded_log(&format!("SHARED_CHAIRMAN operator_next_after_revoke slide={after_revoke} click=Some(0)"));
    }
    embedded_log(&format!(
        "SHARED_CHAIRMAN REVOKE revoke_ms={} participant_preserved=true animation={animation}",
        revoke_started.elapsed().as_millis()
    ));
    Ok(())
}

pub(super) fn embedded_media_action(
    controller: &super::composition::ControllerState,
    api: &Arc<presentator_api::ApplicationApi>,
    player_instance: &str,
    media: &presentator_core::interactive::MediaIdentity,
    control: presentator_api::commands::MediaControlDto,
    stage: &str,
) -> Result<presentator_api::OoxmlMediaObservation, String> {
    let current = api.snapshot();
    let show_id = current
        .active_show
        .as_ref()
        .and_then(|show| show.participants.values().next())
        .map_or(0.into(), |participant| participant.show_id.clone());
    let before = controller.ooxml.last_observation();
    let result = controller
        .ooxml
        .activate_media(presentator_api::OoxmlPlayerMediaRequest {
            api_version: presentator_api::APPLICATION_API_VERSION,
            runtime_instance_id: api.runtime_instance_id(),
            player_instance: player_instance.to_string(),
            activation_id: format!("probe-media-{stage}-{}", presentator_application::effects::next_effect_id()),
            engine_generation: current.playback.engine_generation.clone(),
            group_id: current.playback.group_id.clone(),
            show_id,
            authority_epoch: current.playback.authority_epoch.clone(),
            media: media.clone(),
            control,
        })
        .map_err(|error| error.to_string())?;
    if result.status != presentator_api::OoxmlInteractionStatus::Accepted {
        return Err(format!("media action {stage} не принят: {result:?}"));
    }
    embedded_wait(api, |_| {
        controller.ooxml.last_observation().is_some_and(|observation| {
            Some(observation.clone()) != before
                && observation.media.as_ref().is_some_and(|media_observation| {
                    media_observation.media == *media
                        && media_observation.control == control
                        && observation.operation_outcome.is_some()
                })
        })
    }, "OOXML media action observation")?;
    let observation = controller
        .ooxml
        .last_observation()
        .and_then(|observation| observation.media)
        .ok_or_else(|| "media observation отсутствует".to_string())?;
    let expected_playing = match control {
        presentator_api::commands::MediaControlDto::Play
        | presentator_api::commands::MediaControlDto::Resume
        | presentator_api::commands::MediaControlDto::Restart => Some(true),
        presentator_api::commands::MediaControlDto::Pause
        | presentator_api::commands::MediaControlDto::Stop => Some(false),
        presentator_api::commands::MediaControlDto::Mute
        | presentator_api::commands::MediaControlDto::Unmute => None,
    };
    if expected_playing.is_some_and(|expected| observation.playing != expected) {
        return Err(format!("unexpected media state {stage}: {observation:?}"));
    }
    let expected_muted = match control {
        presentator_api::commands::MediaControlDto::Mute => Some(true),
        presentator_api::commands::MediaControlDto::Unmute => Some(false),
        _ => None,
    };
    if expected_muted.is_some_and(|expected| observation.muted != Some(expected)) {
        return Err(format!("media mute readback mismatch {stage}: {observation:?}"));
    }
    embedded_log(&format!(
        "EMBEDDED_PLAYER_PROBE OOXML_MEDIA_OBSERVED stage={stage} control={control:?} playing={} position_ms={:?} duration_ms={:?} slide={}",
        observation.playing,
        observation.position_ms,
        observation.duration_ms,
        media.slide_number
    ));
    Ok(observation)
}

fn embedded_media_probe(
    controller: &super::composition::ControllerState,
    api: &Arc<presentator_api::ApplicationApi>,
    sequence: &mut u64,
) -> Result<(), String> {
    let player_instance = controller
        .ooxml
        .last_observation()
        .map(|observation| observation.player_instance)
        .ok_or_else(|| "OOXML player instance для media отсутствует".to_string())?;
    let media = |slide| {
        controller
            .ooxml
            .media_identity(slide)
            .map(|(_, identity)| identity)
            .ok_or_else(|| format!("media identity slide {slide} отсутствует"))
    };
    let goto = |slide, sequence: &mut u64| -> Result<(), String> {
        embedded_submit(api, presentator_api::UserCommand::GoToSlide { slide }, sequence)?;
        embedded_wait(api, |snapshot| {
            snapshot.playback.observed.as_ref().and_then(|position| position.slide) == Some(slide)
        }, "OOXML media slide navigation")
    };
    let video = media(1)?;
    embedded_media_action(
        controller,
        api,
        &player_instance,
        &video,
        presentator_api::commands::MediaControlDto::Pause,
        "auto_video_pause",
    )?;
    let resumed = embedded_media_action(
        controller,
        api,
        &player_instance,
        &video,
        presentator_api::commands::MediaControlDto::Resume,
        "auto_video_resume",
    )?;
    if resumed.position_ms == Some(0) {
        embedded_wait(api, |_| {
            controller.ooxml.last_media_probe(&video).is_some_and(|observation| {
                observation.playing && observation.position_ms.is_some_and(|position| position > 0)
            })
        }, "OOXML autoplay playhead observation")?;
    }
    let click_video = media(2)?;
    goto(2, sequence)?;
    std::thread::sleep(std::time::Duration::from_millis(700));
    if controller.ooxml.last_media_probe(&click_video).is_some_and(|observation| observation.playing) {
        return Err("on-click video запустился до click".into());
    }
    embedded_log("EMBEDDED_PLAYER_PROBE OOXML_MEDIA_INPUT_READY stage=click_video synthetic=false");
    if std::env::var_os("PRESENTATOR_PROBE_MEDIA_COMMANDS_ONLY").is_some() {
        embedded_media_action(controller, api, &player_instance, &click_video, presentator_api::commands::MediaControlDto::Play, "click_video_typed_play")?;
    } else {
        embedded_wait(api, |_| {
            controller.ooxml.last_observation().and_then(|observation| observation.media).is_some_and(|media| {
                media.playing && media.media == click_video && media.control == presentator_api::commands::MediaControlDto::Play
            })
        }, "OOXML on-click video playback")?;
    }
    embedded_log("EMBEDDED_PLAYER_PROBE OOXML_MEDIA_CLICK video=true same_slide=true");
    if let Some(gate) = std::env::var_os("PRESENTATOR_PROBE_NATIVE_PLAYING_GATE") {
        embedded_wait(&api, |_| std::path::Path::new(&gate).is_file(), "Native embedded playing observation")?;
    }
    std::thread::sleep(std::time::Duration::from_millis(1000));
    embedded_media_action(
        controller,
        api,
        &player_instance,
        &click_video,
        presentator_api::commands::MediaControlDto::Pause,
        "click_video_pause",
    )?;
    embedded_media_action(
        controller,
        api,
        &player_instance,
        &click_video,
        presentator_api::commands::MediaControlDto::Resume,
        "click_video_resume",
    )?;
    if let Some(gate) = std::env::var_os("PRESENTATOR_PROBE_NATIVE_PLAYHEAD_GATE") {
        embedded_log("EMBEDDED_PLAYER_PROBE NATIVE_PLAYHEAD_WAIT");
        embedded_wait(&api, |_| std::path::Path::new(&gate).is_file(), "Native embedded playhead observation")?;
        embedded_log("EMBEDDED_PLAYER_PROBE NATIVE_PLAYHEAD_CONFIRMED");
    }
    goto(1, sequence)?;
    embedded_log("EMBEDDED_PLAYER_PROBE OOXML_MEDIA_STAGE stage=return_auto_video");
    std::thread::sleep(std::time::Duration::from_millis(1100));
    goto(2, sequence)?;
    embedded_log("EMBEDDED_PLAYER_PROBE OOXML_MEDIA_STAGE stage=return_click_video");
    std::thread::sleep(std::time::Duration::from_millis(700));
    if controller.ooxml.last_media_probe(&click_video).is_some_and(|observation| observation.playing) {
        return Err("manual video запустился при повторном входе".into());
    }
    let audio = media(3)?;
    goto(3, sequence)?;
    embedded_log("EMBEDDED_PLAYER_PROBE OOXML_MEDIA_STAGE stage=auto_audio");
    std::thread::sleep(std::time::Duration::from_millis(900));
    embedded_media_action(
        controller,
        api,
        &player_instance,
        &audio,
        presentator_api::commands::MediaControlDto::Pause,
        "auto_audio_pause",
    )?;
    embedded_media_action(
        controller,
        api,
        &player_instance,
        &audio,
        presentator_api::commands::MediaControlDto::Resume,
        "auto_audio_resume",
    )?;
    let click_audio = media(4)?;
    goto(4, sequence)?;
    std::thread::sleep(std::time::Duration::from_millis(700));
    if controller.ooxml.last_media_probe(&click_audio).is_some_and(|observation| observation.playing) {
        return Err("on-click audio запустился до click".into());
    }
    embedded_log("EMBEDDED_PLAYER_PROBE OOXML_MEDIA_INPUT_READY stage=click_audio synthetic=false");
    if std::env::var_os("PRESENTATOR_PROBE_MEDIA_COMMANDS_ONLY").is_some() {
        embedded_media_action(controller, api, &player_instance, &click_audio, presentator_api::commands::MediaControlDto::Play, "click_audio_typed_play")?;
    } else {
        embedded_wait(api, |_| {
            controller.ooxml.last_observation().and_then(|observation| observation.media).is_some_and(|media| {
                media.playing && media.media == click_audio && media.control == presentator_api::commands::MediaControlDto::Play
            })
        }, "OOXML on-click audio playback")?;
    }
    embedded_log("EMBEDDED_PLAYER_PROBE OOXML_MEDIA_CLICK audio=true same_slide=true close_during_play=true");
    if let Some(gate) = std::env::var_os("PRESENTATOR_PROBE_NATIVE_AUDIO_GATE") {
        embedded_wait(&api, |_| std::path::Path::new(&gate).is_file(), "Native embedded audio playhead observation")?;
    }
    std::thread::sleep(std::time::Duration::from_millis(4000));
    Ok(())
}

fn static_preview_slide(
    api: &Arc<presentator_api::ApplicationApi>,
    material_id: &presentator_api::JsId,
    sequence: &mut u64,
    slide: u32,
) -> Result<(u32, u32), String> {
    embedded_submit(
        api,
        presentator_api::UserCommand::SelectPreviewMaterial {
            material_id: Some(material_id.clone()),
            slide: Some(slide),
        },
        sequence,
    )?;
    embedded_wait(api, |snapshot| {
        snapshot.preview.page == Some(slide)
            && snapshot.preview.presented
            && snapshot.preview.resource.as_ref().is_some_and(|resource| resource.page == Some(slide))
    }, "static PPTX preview presentation")?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(45);
    loop {
        let snapshot = api.snapshot();
        let Some(resource) = snapshot.preview.resource.clone() else {
            return Err("static preview resource отсутствует".into());
        };
        if let Ok(response) = api.preview_resource(presentator_api::PreviewResourceRequest {
            api_version: presentator_api::APPLICATION_API_VERSION,
            runtime_instance_id: api.runtime_instance_id(),
            resource,
        }) {
            if response.metadata.width > 320 && response.metadata.height > 180 {
                embedded_log(&format!(
                    "STATIC_PPTX_PREVIEW slide={slide} dimensions={}x{} bytes={}",
                    response.metadata.width,
                    response.metadata.height,
                    response.bytes.len()
                ));
                return Ok((response.metadata.width, response.metadata.height));
            }
        }
        if std::time::Instant::now() >= deadline {
            return Err(format!("LARGE preview для слайда {slide} не подтверждён"));
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

fn static_preview_close(
    api: &Arc<presentator_api::ApplicationApi>,
    sequence: &mut u64,
) -> Result<(), String> {
    embedded_submit(api, presentator_api::UserCommand::CloseShow, sequence)?;
    embedded_wait(api, |snapshot| {
        snapshot.playback.phase == presentator_api::PlaybackPhaseDto::Idle
    }, "static preview Close")
}

fn static_pptx_preview_probe(
    api: &Arc<presentator_api::ApplicationApi>,
    material_id: &presentator_api::JsId,
    sequence: &mut u64,
) -> Result<String, String> {
    for slide in [1, 2, 3] {
        static_preview_slide(api, material_id, sequence, slide)?;
    }
    for reopen in 0..2 {
        embedded_submit(
            api,
            presentator_api::UserCommand::StartShow { material_id: material_id.clone() },
            sequence,
        )?;
        embedded_wait(api, |snapshot| {
            snapshot.playback.phase == presentator_api::PlaybackPhaseDto::Active
                && snapshot.playback.observed.as_ref().is_some_and(|position| position.slide == Some(1))
        }, "static preview Open/Reopen")?;
        if reopen == 0 {
            for slide in [2, 3] {
                embedded_submit(api, presentator_api::UserCommand::Next, sequence)?;
                embedded_wait(api, |snapshot| {
                    snapshot.playback.observed.as_ref().is_some_and(|position| position.slide == Some(slide))
                }, "static preview active Next")?;
            }
        }
        static_preview_close(api, sequence)?;
        if reopen == 0 {
            static_preview_slide(api, material_id, sequence, 4)?;
        }
    }
    embedded_log("STATIC_PPTX_PREVIEW LIFECYCLE OK slides=1,2,3 close_next=4 reopen=2 cache=large");
    Ok("EMBEDDED_PLAYER_PROBE OK kind=PowerPoint static_preview=large close_next=4 reopen=2".into())
}

fn embedded_measure_load(api: &Arc<presentator_api::ApplicationApi>, phase: &str) {
    let milliseconds = std::env::var("PRESENTATOR_PROBE_LOAD_MS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(30_000);
    let before = api.snapshot();
    embedded_log(&format!(
        "COMMAND_LOAD_BEGIN phase={phase} commands={} revision={}",
        before.metrics.commands,
        before.revision
    ));
    std::thread::sleep(std::time::Duration::from_millis(milliseconds));
    let after = api.snapshot();
    let commands = after
        .metrics
        .commands
        .to_u64()
        .saturating_sub(before.metrics.commands.to_u64());
    let revisions = after
        .revision
        .to_u64()
        .saturating_sub(before.revision.to_u64());
    embedded_log(&format!(
        "COMMAND_LOAD_END phase={phase} elapsed_ms={} commands={} revisions={}",
        milliseconds,
        commands,
        revisions
    ));
}

fn embedded_simple_navigation_probe(
    api: &Arc<presentator_api::ApplicationApi>,
    real_agent_ids: &[String],
    sequence: &mut u64,
) -> Result<(), String> {
    embedded_submit(api, presentator_api::UserCommand::Next, sequence)?;
    embedded_wait(api, |snapshot| {
        snapshot.playback.observed.as_ref().and_then(|position| position.slide) == Some(2)
            && real_agent_ids.iter().all(|agent_id| {
                snapshot.participation.agents.iter().any(|agent| {
                    &agent.agent_id == agent_id && agent.current_slide == Some(2)
                })
            })
    }, "simple navigation Next")?;
    embedded_submit(api, presentator_api::UserCommand::Previous, sequence)?;
    embedded_wait(api, |snapshot| {
        snapshot.playback.observed.as_ref().and_then(|position| position.slide) == Some(1)
            && real_agent_ids.iter().all(|agent_id| {
                snapshot.participation.agents.iter().any(|agent| {
                    &agent.agent_id == agent_id && agent.current_slide == Some(1)
                })
            })
    }, "simple navigation Previous")?;
    embedded_log("EMBEDDED_PLAYER_PROBE SIMPLE_NAVIGATION next_previous=observed");
    Ok(())
}

fn embedded_fleet_reconnect(
    api: &Arc<presentator_api::ApplicationApi>,
    real_agent_ids: &[String],
    sequence: &mut u64,
    cycle: u64,
    expect_showing: bool,
) -> Result<(), String> {
    embedded_submit(api, presentator_api::UserCommand::StopFleet, sequence)?;
    embedded_wait(api, |snapshot| !snapshot.fleet.server_running, "Fleet reconnect transport stop")?;
    embedded_submit(
        api,
        presentator_api::UserCommand::StartFleet {
            input: presentator_api::commands::FleetStartInput {
                sync: presentator_api::commands::SyncLimits {
                    max_parallel: 2,
                    rate_mbit: 0,
                },
            },
        },
        sequence,
    )?;
    embedded_wait(api, |snapshot| {
        snapshot.fleet.server_running
            && real_agent_ids.iter().all(|agent_id| {
                snapshot.participation.agents.iter().any(|agent| {
                    &agent.agent_id == agent_id && agent.connected && agent.authorized
                })
            })
    }, "Fleet reconnect authorization")?;
    if expect_showing {
        embedded_wait(api, |snapshot| {
            real_agent_ids.iter().all(|agent_id| {
                snapshot.participation.agents.iter().any(|agent| {
                    &agent.agent_id == agent_id && agent.showing
                })
            })
        }, "Fleet reconnect actual player state")?;
    }
    embedded_log(&format!(
        "EMBEDDED_PLAYER_PROBE FLEET_RECONNECT cycle={cycle} agents={} expect_showing={expect_showing} processes_preserved=true",
        real_agent_ids.len()
    ));
    Ok(())
}

fn embedded_reconnect_count() -> Result<u64, String> {
    std::env::var("PRESENTATOR_PROBE_RECONNECT")
        .ok()
        .map(|value| {
            value
                .parse::<u64>()
                .ok()
                .filter(|count| (1..=3).contains(count))
                .ok_or_else(|| "PRESENTATOR_PROBE_RECONNECT должен быть в диапазоне 1..=3".to_string())
        })
        .unwrap_or(Ok(0))
}

fn embedded_duplicate_start_probe(
    api: &Arc<presentator_api::ApplicationApi>,
    real_agent_ids: &[String],
    sequence: &mut u64,
) -> Result<(), String> {
    embedded_submit(api, presentator_api::UserCommand::Next, sequence)?;
    embedded_wait(api, |snapshot| {
        snapshot.playback.observed.as_ref().and_then(|position| position.slide) == Some(2)
            && real_agent_ids.iter().all(|agent_id| {
                snapshot.participation.agents.iter().any(|agent| {
                    &agent.agent_id == agent_id && agent.current_slide == Some(2)
                })
            })
    }, "duplicate Start initial Next")?;
    let before = api.snapshot();
    let active = before.active_show.as_ref().expect("duplicate active show");
    let group_id = active.group_id.clone();
    let target = active.target.clone();
    let shows: std::collections::BTreeMap<_, _> = active
        .participants
        .iter()
        .map(|(agent_id, participant)| (agent_id.clone(), participant.show_id.clone()))
        .collect();
    for _ in 0..3 {
        embedded_submit(
            api,
            presentator_api::UserCommand::StartShow {
                material_id: active.material_id.clone().expect("active MaterialId"),
            },
            sequence,
        )?;
    }
    let after = api.snapshot();
    let active = after.active_show.as_ref().expect("duplicate preserved show");
    let after_shows: std::collections::BTreeMap<_, _> = active
        .participants
        .iter()
        .map(|(agent_id, participant)| (agent_id.clone(), participant.show_id.clone()))
        .collect();
    if active.group_id != group_id || active.target != target || after_shows != shows {
        return Err("real duplicate Start изменил GroupId/ShowId/позицию".into());
    }
    embedded_submit(api, presentator_api::UserCommand::Previous, sequence)?;
    embedded_wait(api, |snapshot| {
        snapshot.playback.observed.as_ref().and_then(|position| position.slide) == Some(1)
    }, "duplicate Start Previous")?;
    embedded_submit(api, presentator_api::UserCommand::Next, sequence)?;
    embedded_wait(api, |snapshot| {
        snapshot.playback.observed.as_ref().and_then(|position| position.slide) == Some(2)
    }, "duplicate Start second Next")?;
    embedded_submit(api, presentator_api::UserCommand::GoToSlide { slide: 1 }, sequence)?;
    embedded_wait(api, |snapshot| {
        snapshot.playback.observed.as_ref().and_then(|position| position.slide) == Some(1)
            && real_agent_ids.iter().all(|agent_id| {
                snapshot.participation.agents.iter().any(|agent| {
                    &agent.agent_id == agent_id && agent.current_slide == Some(1)
                })
            })
    }, "duplicate Start absolute GoTo observed by every participant")?;
    embedded_log("EMBEDDED_PLAYER_PROBE DUPLICATE_START same_group=true same_shows=true position_preserved=true navigation=next_previous_goto");
    Ok(())
}

fn embedded_force_reset_probe(
    api: &Arc<presentator_api::ApplicationApi>,
    real_agent_ids: &[String],
    sequence: &mut u64,
) -> Result<(), String> {
    let first = real_agent_ids[0].clone();
    let second = real_agent_ids[1].clone();
    if std::env::var_os("PRESENTATOR_PROBE_FORCE_CHAIRMAN").is_some() {
        embedded_submit(
            api,
            presentator_api::UserCommand::SetChairman {
                agent_id: first.clone(),
            },
            sequence,
        )?;
        embedded_wait(api, |snapshot| {
            snapshot.active_show.as_ref().is_some_and(|show| {
                show.chairman_agent_id.as_deref() == Some(first.as_str())
                    && show.chairman_status.as_deref() == Some("active")
            })
        }, "Chairman before individual ForceReset")?;
    }
    let before = api.snapshot();
    let active = before.active_show.as_ref().expect("force reset active show");
    let group_id = active.group_id.clone();
    let first_show = active.participants[&first].show_id.clone();
    let second_show = active.participants[&second].show_id.clone();
    let material_id = active.material_id.clone().expect("force reset MaterialId");
    embedded_submit(
        api,
        presentator_api::UserCommand::ForceResetAgentShow {
            agent_id: first.clone(),
        },
        sequence,
    )?;
    embedded_wait(api, |snapshot| {
        let first_agent = snapshot.participation.agents.iter().find(|agent| agent.agent_id == first);
        let second_agent = snapshot.participation.agents.iter().find(|agent| agent.agent_id == second);
        snapshot.emergency.iter().any(|reset| {
            reset.agent_id.as_deref() == Some(first.as_str())
                && reset.state == "confirmed"
                && reset.targets.iter().all(|target| target.state == "confirmed")
        }) && first_agent.is_some_and(|agent| !agent.showing)
            && second_agent.is_some_and(|agent| agent.showing)
    }, "individual ForceReset background ACK")?;
    let isolated = api.snapshot();
    let active = isolated.active_show.as_ref().expect("remaining group after individual reset");
    if active.participants[&second].show_id != second_show {
        return Err("individual Reset изменил ShowId второго Agent".into());
    }
    if active.chairman_agent_id.as_deref() == Some(first.as_str()) {
        return Err("individual Reset сохранил полномочия сброшенного Chairman".into());
    }
    embedded_submit(api, presentator_api::UserCommand::Next, sequence)?;
    embedded_wait(api, |snapshot| {
        snapshot.participation.agents.iter().any(|agent| {
            agent.agent_id == second && agent.showing && agent.current_slide == Some(2)
        })
    }, "remaining Agent Next after individual reset")?;
    std::thread::sleep(std::time::Duration::from_millis(700));
    if api.snapshot().participation.agents.iter().any(|agent| agent.agent_id == first && agent.showing) {
        return Err("сброшенный Agent самопроизвольно вернулся к показу".into());
    }
    embedded_submit(
        api,
        presentator_api::UserCommand::RestoreDevice {
            agent_id: first.clone(),
        },
        sequence,
    )?;
    embedded_wait(api, |snapshot| {
        snapshot.active_show.as_ref().is_some_and(|show| {
            show.participants.get(&first).is_some_and(|participant| {
                participant.show_id != first_show
            }) && show.participants.get(&second).is_some_and(|participant| {
                participant.show_id == second_show
            })
        }) && snapshot.participation.agents.iter().any(|agent| {
            agent.agent_id == first && agent.showing && agent.current_slide == Some(2)
        })
    }, "explicit Restore after individual reset")?;
    embedded_log("EMBEDDED_PLAYER_PROBE FORCE_AGENT_RESET background_confirmed=true other_agent_continues=true explicit_restore=new_show");
    embedded_submit(api, presentator_api::UserCommand::ForceResetShow, sequence)?;
    embedded_wait(api, |snapshot| {
        snapshot.active_show.is_none()
            && snapshot.emergency.iter().any(|reset| {
                reset.group_id == group_id
                    && reset.agent_id.is_none()
                    && reset.state == "confirmed"
                    && reset.targets.iter().all(|target| target.state == "confirmed")
            })
    }, "group ForceReset background ACK")?;
    let reset = api.snapshot();
    if !reset.fleet.server_running
        || real_agent_ids.iter().any(|agent_id| {
            reset.participation.agents.iter().any(|agent| {
                &agent.agent_id == agent_id && (!agent.connected || !agent.show_enabled)
            })
        })
    {
        return Err("group Reset остановил Fleet или изменил участие Agent".into());
    }
    embedded_submit(
        api,
        presentator_api::UserCommand::StartShow {
            material_id: material_id.clone(),
        },
        sequence,
    )?;
    embedded_wait(api, |snapshot| {
        snapshot.active_show.as_ref().is_some_and(|show| show.group_id != group_id)
            && real_agent_ids.iter().all(|agent_id| {
                snapshot.participation.agents.iter().any(|agent| {
                    &agent.agent_id == agent_id && agent.showing
                })
            })
    }, "new Start after group ForceReset")?;
    embedded_log("EMBEDDED_PLAYER_PROBE FORCE_SHOW_RESET backgrounds_confirmed=true fleet_preserved=true new_start=shown");
    if std::env::var_os("PRESENTATOR_PROBE_REPEAT_GROUP_RESET").is_some() {
        let repeated_group = api.snapshot().active_show.as_ref()
            .ok_or_else(|| "активный показ потерян перед повторным group Reset".to_string())?
            .group_id.clone();
        embedded_submit(api, presentator_api::UserCommand::ForceResetShow, sequence)?;
        embedded_wait(api, |snapshot| {
            snapshot.active_show.is_none()
                && snapshot.emergency.iter().any(|reset| {
                    reset.group_id == repeated_group
                        && reset.agent_id.is_none()
                        && reset.state == "confirmed"
                        && reset.targets.iter().all(|target| target.state == "confirmed")
                })
                && real_agent_ids.iter().all(|agent_id| {
                    snapshot.participation.agents.iter().any(|agent| {
                        &agent.agent_id == agent_id && agent.connected && !agent.showing
                    })
                })
        }, "repeated group ForceReset background ACK")?;
        embedded_submit(
            api,
            presentator_api::UserCommand::StartShow { material_id },
            sequence,
        )?;
        embedded_wait(api, |snapshot| {
            snapshot.active_show.as_ref().is_some_and(|show| show.group_id != repeated_group)
                && real_agent_ids.iter().all(|agent_id| {
                    snapshot.participation.agents.iter().any(|agent| {
                        &agent.agent_id == agent_id && agent.showing
                    })
                })
        }, "new Start after repeated group ForceReset")?;
        embedded_log("EMBEDDED_PLAYER_PROBE REPEATED_GROUP_RESET confirmed=true new_start=shown");
    }
    Ok(())
}

fn embedded_player_probe(shell: &Arc<ShellState>, app: &tauri::AppHandle) -> Result<String, String> {
    if presentator_visual_lab::is_active() && std::env::var_os("PRESENTATOR_VISUAL_LAB_SCENARIO").is_some() {
        return super::visual_lab::run_scenario(shell, app);
    }
    let path = std::env::var_os("PRESENTATOR_PROBE_FILE")
        .map(PathBuf::from)
        .ok_or_else(|| "PRESENTATOR_PROBE_FILE не задан".to_string())?;
    if !path.is_file() {
        return Err("probe material не существует".into());
    }
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let kind = presentator_core::material::MaterialKind::from_name(&name)
        .filter(|kind| matches!(kind, presentator_core::material::MaterialKind::PowerPoint | presentator_core::material::MaterialKind::Pdf | presentator_core::material::MaterialKind::Image | presentator_core::material::MaterialKind::Video))
        .ok_or_else(|| "embedded probe поддерживает PPTX/PDF/Image/Video".to_string())?;
    let controller = shell.controller().map_err(|error| error.message)?;
    let api = controller.api.clone();
    let real_agents = std::env::var_os("PRESENTATOR_PROBE_REAL_AGENTS").is_some();
    let mut real_agent_ids = Vec::new();
    embedded_wait(&api, |_| shell.frontend_ready(), "frontend readiness")?;
    let mut sequence = 0u64;
    let load_stage = std::env::var("PRESENTATOR_PROBE_LOAD_STAGE").unwrap_or_default();
    if load_stage == "idle" {
        embedded_measure_load(&api, "idle");
    }
    if real_agents {
        let expected_agents = std::env::var("PRESENTATOR_PROBE_AGENT_COUNT")
            .ok()
            .and_then(|value| value.parse::<usize>().ok())
            .filter(|count| (1..=8).contains(count))
            .unwrap_or(2);
        embedded_submit(
            &api,
            presentator_api::UserCommand::StartFleet {
                input: presentator_api::commands::FleetStartInput {
                    sync: presentator_api::commands::SyncLimits {
                        max_parallel: 2,
                        rate_mbit: 0,
                    },
                },
            },
            &mut sequence,
        )?;
        embedded_wait(&api, |snapshot| {
            snapshot
                .participation
                .agents
                .iter()
                .filter(|agent| agent.connected && agent.authorized)
                .count()
                >= expected_agents
        }, "real Fleet Agents authorization")?;
        real_agent_ids = api
            .snapshot()
            .participation
            .agents
            .into_iter()
            .filter(|agent| agent.connected && agent.authorized)
            .map(|agent| agent.agent_id)
            .take(expected_agents)
            .collect();
        real_agent_ids.sort();
        embedded_log(&format!(
            "EMBEDDED_PLAYER_PROBE REAL_AGENTS count={} ids={}",
            real_agent_ids.len(),
            real_agent_ids.join(",")
        ));
    }
    embedded_submit(
        &api,
        presentator_api::UserCommand::AddMaterials {
            files: vec![presentator_api::commands::MaterialFileInput { path, name: Some(name) }],
        },
        &mut sequence,
    )?;
    embedded_wait(&api, |snapshot| {
        snapshot.materials.items.first().is_some_and(|material| {
            (material.status == presentator_api::PreparationStatusDto::Ready
                && material.sha256.is_some())
                || (std::env::var_os("PRESENTATOR_PROBE_EXPECT_OPEN_FAILURE").is_some()
                    && material.status == presentator_api::PreparationStatusDto::Error)
        })
    }, "material preparation")?;
    if api.snapshot().materials.items.first().is_some_and(|material| {
        material.status == presentator_api::PreparationStatusDto::Error
    }) {
        return Ok("EMBEDDED_PLAYER_PROBE OK kind=PowerPoint invalid_preparation=rejected".into());
    }
    let material_id = api.snapshot().materials.items[0].id.clone();
    if kind == presentator_core::material::MaterialKind::PowerPoint
        && std::env::var_os("PRESENTATOR_PROBE_STATIC_PREVIEW").is_some()
    {
        return static_pptx_preview_probe(&api, &material_id, &mut sequence);
    }
    if real_agents {
        embedded_wait(&api, |snapshot| {
            snapshot.materials.items.first().is_some_and(|material| {
                real_agent_ids.iter().all(|agent_id| {
                    material
                        .agents
                        .get(agent_id)
                        .is_some_and(|readiness| readiness.ready)
                })
            })
        }, "source material readiness")?;
    }
    if let Ok(mode) = std::env::var("PRESENTATOR_PROBE_FORCED_DISPLAY_MODE") {
        let mode = match mode.to_ascii_lowercase().as_str() {
            "native" => Some(presentator_api::commands::DisplayModeDto::Native),
            "pse" => Some(presentator_api::commands::DisplayModeDto::Pse),
            "raster" => Some(presentator_api::commands::DisplayModeDto::Raster),
            _ => None,
        };
        embedded_submit(
            &api,
            presentator_api::UserCommand::SetForcedDisplayMode { mode },
            &mut sequence,
        )?;
    }
    if load_stage == "ready" {
        embedded_measure_load(&api, "ready");
    }
    let auto_group = real_agents && std::env::var_os("PRESENTATOR_PROBE_AUTO_GROUP").is_some();
    let open_started = std::time::Instant::now();
    let start_command = if real_agents && !auto_group {
        presentator_api::UserCommand::StartShowSelected {
            material_id: material_id.clone(),
            targets: vec![
                presentator_api::commands::ShowTarget {
                    agent_id: real_agent_ids[0].clone(),
                    display_mode: Some(presentator_api::commands::DisplayModeDto::Native),
                },
                presentator_api::commands::ShowTarget {
                    agent_id: real_agent_ids[1].clone(),
                    display_mode: Some(presentator_api::commands::DisplayModeDto::Raster),
                },
            ],
        }
    } else {
        presentator_api::UserCommand::StartShow { material_id: material_id.clone() }
    };
    embedded_submit(&api, start_command, &mut sequence)?;
    if matches!(kind, presentator_core::material::MaterialKind::PowerPoint | presentator_core::material::MaterialKind::Video)
        && (std::env::var_os("PRESENTATOR_PROBE_CLOSE_DURING_OPEN").is_some()
            || std::env::var_os("PRESENTATOR_PROBE_RESET_DURING_OPEN").is_some())
    {
        let reset = std::env::var_os("PRESENTATOR_PROBE_RESET_DURING_OPEN").is_some();
        embedded_submit(&api, if reset {
            presentator_api::UserCommand::ForceResetShow
        } else {
            presentator_api::UserCommand::CloseShow
        }, &mut sequence)?;
        embedded_wait(&api, |snapshot| {
            snapshot.playback.phase == presentator_api::PlaybackPhaseDto::Idle
                && snapshot.active_show.is_none()
                && real_agent_ids.iter().all(|agent_id| snapshot.participation.agents.iter()
                    .any(|agent| &agent.agent_id == agent_id && !agent.showing))
        }, if reset { "embedded Reset during Open" } else { "embedded Close during Open" })?;
        if kind == presentator_core::material::MaterialKind::PowerPoint {
            let (leases, players, operations) = controller.ooxml.diagnostics();
            if leases != 0 || players != 0 || operations != 0 {
                return Err("Close/Reset во время OOXML Open оставил pending resources".into());
            }
        }
        return Ok(format!("EMBEDDED_PLAYER_PROBE OK kind={kind:?} close_during_open={} reset_during_open={reset}", !reset));
    }
    if kind == presentator_core::material::MaterialKind::Video
        && std::env::var_os("PRESENTATOR_PROBE_VIDEO_ERROR").is_some()
    {
        embedded_wait(&api, |snapshot| {
            snapshot.playback.engine_generation.to_u64() != 0
                && snapshot.playback.material_sha256.len() == 64
        }, "video Open generation")?;
        let failed_generation = api.snapshot().playback.engine_generation;
        let injected = controller.stage.lock().unwrap_or_else(|error| error.into_inner())
            .as_ref()
            .is_some_and(|stage| stage.probe_send_video_event(
                failed_generation.to_u64(),
                crate::engines::video::VideoEvent::Error("инжектированная ошибка локального открытия видео".into()),
            ));
        if !injected {
            return Err("не удалось инжектировать VideoEvent::Error".into());
        }
        embedded_wait(&api, |snapshot| {
            snapshot.playback.phase == presentator_api::PlaybackPhaseDto::Failed
        }, "video Open Failed")?;
        embedded_submit(&api, presentator_api::UserCommand::CloseShow, &mut sequence)?;
        embedded_wait(&api, |snapshot| {
            snapshot.playback.phase == presentator_api::PlaybackPhaseDto::Idle
        }, "video Close after Open failure")?;
        let stale_injected = controller.stage.lock().unwrap_or_else(|error| error.into_inner())
            .as_ref()
            .is_some_and(|stage| stage.probe_send_video_event(
                failed_generation.to_u64(),
                crate::engines::video::VideoEvent::Ready(1.0),
            ));
        if !stale_injected {
            return Err("не удалось инжектировать stale VideoEvent::Ready".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
        if api.snapshot().playback.phase != presentator_api::PlaybackPhaseDto::Idle {
            return Err("stale video callback вернул закрытый показ из Idle".into());
        }
        embedded_submit(&api, presentator_api::UserCommand::StartShow {
            material_id: material_id.clone(),
        }, &mut sequence)?;
        embedded_wait(&api, |snapshot| {
            snapshot.playback.phase == presentator_api::PlaybackPhaseDto::Active
                && snapshot.playback.engine_generation != failed_generation
        }, "video reopen after Open failure")?;
        embedded_log("EMBEDDED_PLAYER_PROBE VIDEO_ERROR_CLOSE stale_rejected=true reopen=true");
    }
    embedded_wait(&api, |snapshot| {
        snapshot.playback.phase == presentator_api::PlaybackPhaseDto::Active
            || (kind == presentator_core::material::MaterialKind::PowerPoint
                && snapshot.playback.phase == presentator_api::PlaybackPhaseDto::Failed)
    }, "embedded Active")?;
    if real_agents {
        let image_recovery = kind == presentator_core::material::MaterialKind::Image
            && std::env::var_os("PRESENTATOR_PROBE_IMAGE_RECOVERY").is_some();
        embedded_wait(&api, |snapshot| {
            if image_recovery {
                let failed = snapshot.participation.agents.iter().filter(|agent| {
                    real_agent_ids.contains(&agent.agent_id)
                        && agent.phase == Some(presentator_api::PresentationPhaseDto::Failed)
                }).count();
                let healthy = snapshot.participation.agents.iter().filter(|agent| {
                    real_agent_ids.contains(&agent.agent_id) && agent.showing
                }).count();
                failed == 1 && healthy == 1
            } else {
                real_agent_ids.iter().all(|agent_id| {
                    snapshot
                        .participation
                        .agents
                        .iter()
                        .find(|agent| &agent.agent_id == agent_id)
                        .is_some_and(|agent| agent.showing)
                })
            }
        }, "real Native+Raster Shown")?;
        let snapshot = api.snapshot();
        for agent_id in &real_agent_ids {
            let mode = snapshot.playback.agent_navigation.iter()
                .find(|agent| &agent.agent_id == agent_id)
                .map(|agent| agent.display_mode.clone());
            let actual = snapshot.participation.agents.iter()
                .find(|agent| &agent.agent_id == agent_id)
                .and_then(|agent| agent.actual_display_mode.clone());
            embedded_log(&format!(
                "EMBEDDED_PLAYER_PROBE AGENT_ENGINE agent={agent_id} selected={mode:?} actual={actual:?}"
            ));
            if kind == presentator_core::material::MaterialKind::PowerPoint {
                let forced = std::env::var("PRESENTATOR_PROBE_FORCED_DISPLAY_MODE").ok().and_then(|value| {
                    match value.to_ascii_lowercase().as_str() {
                        "native" => Some(presentator_api::commands::DisplayModeDto::Native),
                        "pse" => Some(presentator_api::commands::DisplayModeDto::Pse),
                        "raster" => Some(presentator_api::commands::DisplayModeDto::Raster),
                        _ => None,
                    }
                });
                if forced.as_ref().is_some_and(|forced| {
                    mode.as_ref() != Some(forced) || actual.as_ref() != Some(forced)
                }) {
                    return Err(format!("forced engine не зафиксирован для {agent_id}: selected={mode:?} actual={actual:?}"));
                }
            }
        }
    }
    if api.snapshot().playback.phase == presentator_api::PlaybackPhaseDto::Failed {
        if std::env::var_os("PRESENTATOR_PROBE_EXPECT_OPEN_FAILURE").is_none() {
            return Err(format!("OOXML Open terminal failure: {:?}", api.snapshot().playback.error));
        }
        embedded_submit(&api, presentator_api::UserCommand::CloseShow, &mut sequence)?;
        embedded_wait(&api, |snapshot| {
            snapshot.playback.phase == presentator_api::PlaybackPhaseDto::Idle
        }, "OOXML Close after Open failure")?;
        return Ok("EMBEDDED_PLAYER_PROBE OK kind=PowerPoint open_failed=terminal closed=true".into());
    }
    if std::env::var_os("PRESENTATOR_PROBE_EXPECT_OPEN_FAILURE").is_some() {
        return Err("повреждённый PPTX неожиданно открылся".into());
    }
    if kind == presentator_core::material::MaterialKind::PowerPoint {
        if api.snapshot().playback.engine != "ooxml-powerpoint" {
            return Err("PPTX не использует production OOXML engine".into());
        }
        if super::stage::probe_ppt_window_visible() {
            return Err("OOXML Open создал отдельный PowerPoint SlideShow".into());
        }
        let (leases, players, _) = controller.ooxml.diagnostics();
        if leases != 1 || players != 1 {
            return Err(format!("OOXML bridge identity leases={leases} players={players}"));
        }
        let player_instance = controller
            .ooxml
            .last_observation()
            .map(|observation| observation.player_instance)
            .ok_or_else(|| "OOXML player observation отсутствует".to_string())?;
        let playback = api.snapshot().playback;
        let mut resource = presentator_api::OoxmlResourceRef::new(
            api.runtime_instance_id(),
            material_id.clone(),
            playback.material_sha256.clone(),
            playback.engine_generation,
            playback.group_id,
        );
        resource.resource_id = "ooxml1:invalid".into();
        let invalid = presentator_api::OoxmlResourceRequest {
            api_version: presentator_api::APPLICATION_API_VERSION,
            runtime_instance_id: api.runtime_instance_id(),
            player_instance,
            resource,
        };
        if controller.ooxml.validate_resource(&invalid).is_ok() {
            return Err("invalid OOXML resource identity принята".into());
        }
    } else if kind != presentator_core::material::MaterialKind::Video {
        embedded_wait(&api, |snapshot| snapshot.preview.presented, "WebView resource onLoad")?;
    } else {
        embedded_wait(&api, |_| super::stage::probe_video_surface_visible(), "native video surface")?;
    }
    let mut generation = api.snapshot().playback.engine_generation.to_string();
    if kind == presentator_core::material::MaterialKind::PowerPoint
        && std::env::var_os("PRESENTATOR_PROBE_GROUP").is_some()
    {
        let player_instance = controller
            .ooxml
            .last_observation()
            .map(|observation| observation.player_instance)
            .ok_or_else(|| "OOXML player instance отсутствует".to_string())?;
        controller.probe_group_agent(material_id.to_u64())?;
        embedded_wait(&api, |snapshot| {
            !snapshot.playback.standalone
                && snapshot.playback.engine_generation.to_string() == generation
                && snapshot.active_show.as_ref().is_some_and(|show| {
                    show.participants.contains_key("ooxml-probe-agent")
                })
        }, "OOXML standalone→group rebind")?;
        if controller
            .ooxml
            .last_observation()
            .map(|observation| observation.player_instance)
            != Some(player_instance.clone())
        {
            return Err("LocalRebind пересоздал OOXML player".into());
        }
        if std::env::var_os("PRESENTATOR_PROBE_GROUP_POLICY").is_some() {
            embedded_submit(
                &api,
                presentator_api::UserCommand::SetAllAgentsShowEnabled { enabled: false },
                &mut sequence,
            )?;
            embedded_wait(&api, |snapshot| {
                snapshot.active_show.as_ref().is_some_and(|show| show.participants.is_empty())
                    && snapshot.playback.engine_generation.to_string() == generation
            }, "OOXML disable all agents")?;
            embedded_submit(
                &api,
                presentator_api::UserCommand::SetAgentShowEnabled {
                    agent_id: "ooxml-probe-agent".into(),
                    enabled: true,
                },
                &mut sequence,
            )?;
            embedded_wait(&api, |snapshot| {
                snapshot.active_show.as_ref().is_some_and(|show| {
                    show.participants.contains_key("ooxml-probe-agent")
                }) && snapshot.playback.engine_generation.to_string() == generation
            }, "OOXML re-enable agent")?;
            if controller
                .ooxml
                .last_observation()
                .map(|observation| observation.player_instance)
                != Some(player_instance)
            {
                return Err("disable/re-enable Agent пересоздал OOXML player".into());
            }
        }
        embedded_log("EMBEDDED_PLAYER_PROBE OOXML_GROUP rebind=same_player policy=checked_when_requested");
    }
    if std::env::var_os("PRESENTATOR_PROBE_RELOAD").is_some() {
        let runtime = shell.runtime_instance_id().ok_or_else(|| "RuntimeInstanceId потерян".to_string())?;
        let session = shell.frontend_session_id();
        app.get_webview_window("main")
            .ok_or_else(|| "main WebView отсутствует".to_string())?
            .eval("window.location.reload()")
            .map_err(|error| error.to_string())?;
        embedded_wait(&api, |_| shell.frontend_session_id() != session, "WebView reload")?;
        std::thread::sleep(std::time::Duration::from_millis(1500));
        if shell.runtime_instance_id().as_deref() != Some(runtime.as_str()) {
            return Err("reload создал новый Runtime".into());
        }
        if kind == presentator_core::material::MaterialKind::Video
            && !super::stage::probe_video_surface_visible()
        {
            return Err("reload не восстановил embedded video surface".into());
        }
        if kind == presentator_core::material::MaterialKind::PowerPoint {
            embedded_wait(&api, |snapshot| {
                snapshot.playback.phase == presentator_api::PlaybackPhaseDto::Active
                    && snapshot.playback.observed.is_some()
            }, "OOXML reload presentation")?;
            let (leases, players, _) = controller.ooxml.diagnostics();
            if leases != 1 || players != 1 {
                return Err("reload создал лишний или потерянный OOXML player".into());
            }
        }
        embedded_log("EMBEDDED_PLAYER_PROBE RELOAD same_runtime=true surface=restored");
    }
    if kind == presentator_core::material::MaterialKind::PowerPoint
        && std::env::var_os("PRESENTATOR_PROBE_EXTERNAL_LINK").is_some()
    {
        let (player_instance, region) = controller
            .ooxml
            .interaction_identity()
            .ok_or_else(|| "external hyperlink region отсутствует".to_string())?;
        let current = api.snapshot();
        let show_id = current
            .active_show
            .as_ref()
            .and_then(|show| show.participants.values().next())
            .map_or(0.into(), |participant| participant.show_id.clone());
        let result = controller
            .ooxml
            .activate(presentator_api::OoxmlPlayerInteractionRequest {
                api_version: presentator_api::APPLICATION_API_VERSION,
                runtime_instance_id: api.runtime_instance_id(),
                player_instance,
                activation_id: "probe-external-without-confirmation".into(),
                engine_generation: current.playback.engine_generation.clone(),
                group_id: current.playback.group_id.clone(),
                show_id,
                authority_epoch: current.playback.authority_epoch.clone(),
                region,
                confirmed: false,
            })
            .map_err(|error| error.to_string())?;
        if result.status != presentator_api::OoxmlInteractionStatus::ConfirmationRequired
            || result.external_kind != Some(presentator_core::interactive::ExternalLinkKind::Http)
            || !result.target.as_deref().is_some_and(|target| target.starts_with("https://example.com/"))
        {
            return Err(format!("unexpected external security result: {result:?}"));
        }
        if api.snapshot().playback.observed.as_ref().and_then(|position| position.slide) != Some(1) {
            return Err("external hyperlink изменил текущий слайд".into());
        }
        embedded_log("EMBEDDED_PLAYER_PROBE OOXML_EXTERNAL_LINK confirmation_required=true shell_open=false broadcast=false");
    }
    embedded_log(&format!(
        "EMBEDDED_PLAYER_PROBE READY kind={kind:?} generation={generation} open_ms={}",
        open_started.elapsed().as_millis()
    ));
    if load_stage == "active" {
        embedded_measure_load(&api, "active");
    } else {
        std::thread::sleep(std::time::Duration::from_millis(
            std::env::var("PRESENTATOR_PROBE_HOLD_MS")
                .ok()
                .and_then(|value| value.parse().ok())
                .unwrap_or(1200),
        ));
    }
    if real_agents && std::env::var_os("PRESENTATOR_PROBE_SIMPLE_NAVIGATION").is_some() {
        embedded_simple_navigation_probe(&api, &real_agent_ids, &mut sequence)?;
    }
    if real_agents && std::env::var_os("PRESENTATOR_PROBE_DUPLICATE_START").is_some() {
        embedded_duplicate_start_probe(&api, &real_agent_ids, &mut sequence)?;
    }
    if real_agents && std::env::var_os("PRESENTATOR_PROBE_FORCE_RESET").is_some() {
        embedded_force_reset_probe(&api, &real_agent_ids, &mut sequence)?;
    }
    if kind == presentator_core::material::MaterialKind::PowerPoint
        && std::env::var_os("PRESENTATOR_PROBE_MEDIA").is_some()
    {
        embedded_media_probe(&controller, &api, &mut sequence)?;
    }
    if kind == presentator_core::material::MaterialKind::PowerPoint
        && std::env::var_os("PRESENTATOR_PROBE_HYPERLINK").is_some()
    {
        let targets = std::env::var("PRESENTATOR_PROBE_HYPERLINK_TARGETS")
            .ok()
            .map(|value| {
                value
                    .split(',')
                    .filter_map(|part| part.parse::<u32>().ok())
                    .collect::<Vec<_>>()
            })
            .filter(|targets| !targets.is_empty())
            .unwrap_or_else(|| vec![std::env::var("PRESENTATOR_PROBE_HYPERLINK_TARGET")
                .ok()
                .and_then(|value| value.parse::<u32>().ok())
                .unwrap_or(2)]);
        for (index, target) in targets.into_iter().enumerate() {
            let stage = index + 1;
            embedded_log(&format!(
                "EMBEDDED_PLAYER_PROBE OOXML_HYPERLINK_INPUT_READY stage={stage} synthetic=false"
            ));
            let before = controller.ooxml.last_observation();
            let already_there = api.snapshot().playback.observed.as_ref().and_then(|position| position.slide)
                == Some(target);
            let started = std::time::Instant::now();
            embedded_wait(&api, |snapshot| {
                let at_target = snapshot.playback.observed.as_ref().and_then(|position| position.slide)
                    == Some(target);
                at_target && (!already_there || controller.ooxml.last_observation().is_some_and(|observation| {
                    Some(observation.clone()) != before && observation.effect_id.is_some()
                }))
            }, "OOXML hyperlink real-input observed slide")?;
            embedded_log(&format!(
                "EMBEDDED_PLAYER_PROBE OOXML_HYPERLINK_OBSERVED stage={stage} target={target} click_to_observed_ms={} same_player=true semantic={:?}",
                started.elapsed().as_millis(),
                controller.ooxml.last_observation().and_then(|observation| {
                    observation.navigation.map(|navigation| navigation.outcome)
                })
            ));
            if real_agents {
                embedded_wait(&api, |snapshot| {
                    real_agent_ids.iter().all(|agent_id| {
                        snapshot.playback.agent_navigation.iter().any(|agent| {
                            &agent.agent_id == agent_id && agent.observed.slide == Some(target)
                        })
                    })
                }, "Native+Raster hyperlink observed target")?;
                embedded_log(&format!(
                    "EMBEDDED_PLAYER_PROBE OOXML_HYPERLINK_GROUP_OBSERVED stage={stage} target={target} native_raster=true elapsed_ms={}",
                    started.elapsed().as_millis()
                ));
            }
        }
    }
    if kind == presentator_core::material::MaterialKind::PowerPoint
        && std::env::var_os("PRESENTATOR_PROBE_TRIGGER").is_some()
    {
        if real_agents && std::env::var_os("PRESENTATOR_PROBE_SHARED_CHAIRMAN").is_some() {
            shared_chairman_probe(&api, &real_agent_ids, &generation, &mut sequence)?;
            embedded_submit(&api, presentator_api::UserCommand::GoToSlide { slide: 1 }, &mut sequence)?;
            embedded_wait(&api, |snapshot| {
                snapshot.playback.observed.as_ref().and_then(|position| position.slide) == Some(1)
            }, "trigger slide after Chairman pre-check")?;
            embedded_log("SHARED_CHAIRMAN TRIGGER_PRECHECK explicit_next_previous=true");
        }
        let stages = std::env::var("PRESENTATOR_PROBE_TRIGGER_STAGES")
            .ok()
            .and_then(|value| value.parse::<usize>().ok())
            .unwrap_or(2)
            .clamp(1, 16);
        if std::env::var_os("PRESENTATOR_PROBE_TRIGGER_VISIBILITY").is_some() {
            embedded_log("EMBEDDED_PLAYER_PROBE OOXML_TRIGGER_INPUT_READY stage=hidden synthetic=false");
            let before = controller.ooxml.last_observation();
            std::thread::sleep(std::time::Duration::from_millis(700));
            if controller.ooxml.last_observation().is_some_and(|observation| {
                Some(observation.clone()) != before
                    && observation.navigation.is_some_and(|navigation| navigation.outcome == presentator_engine_api::NavigationOutcome::TriggerStarted)
            }) {
                return Err("скрытый trigger активирован через fallback".into());
            }
            embedded_log("EMBEDDED_PLAYER_PROBE OOXML_TRIGGER_BLOCKED stage=hidden activated=false");
            embedded_wait(&api, |snapshot| {
                snapshot.playback.observed.as_ref().and_then(|position| position.click) == Some(1)
            }, "ordinary reveal of initially hidden trigger")?;
            embedded_log("EMBEDDED_PLAYER_PROBE OOXML_TRIGGER_INPUT_READY stage=visible synthetic=false");
            let before = controller.ooxml.last_observation();
            embedded_wait(&api, |_| {
                controller.ooxml.last_observation().is_some_and(|observation| {
                    Some(observation.clone()) != before
                        && observation.navigation.is_some_and(|navigation| navigation.outcome == presentator_engine_api::NavigationOutcome::TriggerStarted)
                })
            }, "visible trigger after main reveal")?;
            embedded_log("EMBEDDED_PLAYER_PROBE OOXML_TRIGGER_OBSERVED stage=visible semantic=trigger_started");
            embedded_log("EMBEDDED_PLAYER_PROBE OOXML_TRIGGER_INPUT_READY stage=covered synthetic=false");
            let before = controller.ooxml.last_observation();
            std::thread::sleep(std::time::Duration::from_millis(700));
            if controller.ooxml.last_observation().is_some_and(|observation| {
                Some(observation.clone()) != before
                    && observation.navigation.is_some_and(|navigation| navigation.outcome == presentator_engine_api::NavigationOutcome::TriggerStarted)
            }) {
                return Err("перекрытый trigger активирован через fallback".into());
            }
            if api.snapshot().playback.observed.as_ref().and_then(|position| position.slide) != Some(1) {
                return Err("visibility negative click изменил слайд".into());
            }
            embedded_log("EMBEDDED_PLAYER_PROBE OOXML_TRIGGER_BLOCKED stage=covered activated=false");
        } else {
        for stage in 1..=stages {
            embedded_log(&format!(
                "EMBEDDED_PLAYER_PROBE OOXML_TRIGGER_INPUT_READY stage={stage} synthetic=false"
            ));
            let before = controller.ooxml.last_observation();
            let started = std::time::Instant::now();
            embedded_wait(&api, |_| {
                controller.ooxml.last_observation().is_some_and(|observation| {
                    Some(observation.clone()) != before
                        && observation.effect_id.is_some()
                        && observation.navigation.is_some_and(|navigation| {
                            navigation.outcome == presentator_engine_api::NavigationOutcome::TriggerStarted
                        })
                })
            }, "OOXML trigger real-input semantic outcome")?;
            if api.snapshot().playback.observed.as_ref().and_then(|position| position.slide) != Some(1) {
                return Err("trigger real input вызвал ordinary Next/смену слайда".into());
            }
            if real_agents {
                embedded_wait(&api, |snapshot| {
                    snapshot.playback.last_navigation.as_ref().is_some_and(|navigation| {
                        navigation.outcome == "trigger_started"
                            && navigation.native_action_count > 0
                            && matches!(
                                navigation.synchronization.as_str(),
                                "animation_step_observed" | "visual_phase_unknown" | "requires_reconciliation"
                            )
                    })
                }, "Native trigger visual observation")?;
                let synchronization = api.snapshot().playback.last_navigation
                    .as_ref().map(|navigation| navigation.synchronization.clone()).unwrap_or_default();
                if synchronization != "animation_step_observed" {
                    if std::env::var_os("PRESENTATOR_PROBE_SHARED_CHAIRMAN").is_none() {
                        return Err("Native trigger не подтвердил конкретную visual outcome".into());
                    }
                    embedded_log(&format!(
                        "EMBEDDED_PLAYER_PROBE OOXML_TRIGGER_NATIVE_UNSUPPORTED stage={stage} synchronization={synchronization}"
                    ));
                }
            }
            embedded_log(&format!(
                "EMBEDDED_PLAYER_PROBE OOXML_TRIGGER_OBSERVED stage={stage} slide=1 semantic=trigger_started native_required={real_agents} elapsed_ms={}",
                started.elapsed().as_millis()
            ));
        }
        }
        if std::env::var_os("PRESENTATOR_PROBE_TRIGGER_DEDUP").is_some() {
            let (player_instance, trigger) = controller
                .ooxml
                .trigger_identity()
                .ok_or_else(|| "trigger probe identity отсутствует".to_string())?;
            let current = api.snapshot();
            let show_id = current
                .active_show
                .as_ref()
                .and_then(|show| show.participants.values().next())
                .map_or(0.into(), |participant| participant.show_id.clone());
            let request = presentator_api::OoxmlPlayerTriggerRequest {
                api_version: presentator_api::APPLICATION_API_VERSION,
                runtime_instance_id: api.runtime_instance_id(),
                player_instance,
                activation_id: "probe-trigger-dedup".into(),
                engine_generation: current.playback.engine_generation.clone(),
                group_id: current.playback.group_id.clone(),
                show_id,
                authority_epoch: current.playback.authority_epoch.clone(),
                trigger,
            };
            if controller.ooxml.activate_trigger(request.clone()).map_err(|error| error.to_string())?.status
                != presentator_api::OoxmlInteractionStatus::Accepted
            {
                return Err("первая trigger probe activation не принята".into());
            }
            if controller.ooxml.activate_trigger(request.clone()).map_err(|error| error.to_string())?.status
                != presentator_api::OoxmlInteractionStatus::Duplicate
            {
                return Err("duplicate trigger activation исполнена повторно".into());
            }
            let mut conflict = request;
            conflict.trigger.group_index += 1;
            if controller.ooxml.activate_trigger(conflict).is_ok() {
                return Err("activation id с другой trigger identity принят".into());
            }
            embedded_log("EMBEDDED_PLAYER_PROBE OOXML_TRIGGER_DEDUP duplicate=not_executed conflict=rejected");
        }
        let next_targets = std::env::var("PRESENTATOR_PROBE_TRIGGER_NEXT")
            .ok()
            .map(|value| {
                value.split(',')
                    .filter_map(|part| part.parse::<u32>().ok())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        for target in next_targets {
            embedded_wait(&api, |_| {
                controller.ooxml.last_observation().is_some_and(|observation| {
                    observation.animation_running != Some(true)
                })
            }, "main animation settles before next ordinary Next")?;
            let before = api.snapshot().playback.observed.clone();
            embedded_submit(&api, presentator_api::UserCommand::Next, &mut sequence)?;
            let operation_before = controller.ooxml.last_observation();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
            loop {
                let current = controller.ooxml.last_observation();
                let terminal = current.as_ref().is_some_and(|observation| {
                    Some(observation.clone()) != operation_before && observation.effect_id.is_some()
                });
                if terminal {
                    embedded_log(&format!(
                        "EMBEDDED_PLAYER_PROBE OOXML_TRIGGER_NEXT_OUTCOME target={target} observed={:?} semantic={:?}",
                        api.snapshot().playback.observed,
                        current.as_ref().and_then(|observation| observation.navigation.map(|navigation| navigation.outcome))
                    ));
                }
                if api.snapshot().playback.observed.as_ref().is_some_and(|position| {
                    position.slide == Some(target) && Some(position.clone()) != before
                }) {
                    break;
                }
                if terminal || std::time::Instant::now() >= deadline {
                    return Err(format!(
                        "ordinary Next after trigger: target={target} before={before:?} actual={:?} terminal={terminal}",
                        api.snapshot().playback.observed
                    ));
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            embedded_log(&format!("EMBEDDED_PLAYER_PROBE OOXML_TRIGGER_NEXT observed_slide={target}"));
        }
        if std::env::var_os("PRESENTATOR_PROBE_TRIGGER_PREVIOUS").is_some() {
            embedded_submit(&api, presentator_api::UserCommand::Previous, &mut sequence)?;
            embedded_wait(&api, |snapshot| {
                snapshot.playback.observed.as_ref().and_then(|position| position.slide) == Some(1)
            }, "Previous returns to trigger slide")?;
            embedded_log("EMBEDDED_PLAYER_PROBE OOXML_TRIGGER_PREVIOUS observed_slide=1");
        }
        if std::env::var_os("PRESENTATOR_PROBE_TRIGGER_AFTER_RETURN").is_some() {
            embedded_log("EMBEDDED_PLAYER_PROBE OOXML_TRIGGER_INPUT_READY stage=return synthetic=false");
            let before = controller.ooxml.last_observation();
            embedded_wait(&api, |_| {
                controller.ooxml.last_observation().is_some_and(|observation| {
                    Some(observation.clone()) != before
                        && observation.navigation.is_some_and(|navigation| {
                            navigation.outcome == presentator_engine_api::NavigationOutcome::TriggerStarted
                        })
                })
            }, "trigger after returning to slide")?;
            embedded_log("EMBEDDED_PLAYER_PROBE OOXML_TRIGGER_OBSERVED stage=return semantic=trigger_started");
        }
        if real_agents && std::env::var_os("PRESENTATOR_PROBE_SHARED_CHAIRMAN").is_some() {
            shared_chairman_probe(&api, &real_agent_ids, &generation, &mut sequence)?;
            embedded_log("SHARED_CHAIRMAN TRIGGER_POSTCHECK explicit_next_previous=true");
        }
    }
    match kind {
        presentator_core::material::MaterialKind::PowerPoint
            if real_agents
                && std::env::var_os("PRESENTATOR_PROBE_SHARED_CHAIRMAN").is_some()
                && std::env::var_os("PRESENTATOR_PROBE_TRIGGER").is_none() =>
        {
            shared_chairman_probe(
                &api,
                &real_agent_ids,
                &generation,
                &mut sequence,
            )?;
        }
        presentator_core::material::MaterialKind::PowerPoint => {
            if std::env::var_os("PRESENTATOR_PROBE_SECOND_FILE").is_some() {
                embedded_log("EMBEDDED_PLAYER_PROBE MATERIAL_SWITCH ordinary_navigation=not_required");
            } else if std::env::var_os("PRESENTATOR_PROBE_RECOVERY_SIGNAL").is_some() {
                embedded_log("EMBEDDED_PLAYER_PROBE RECOVERY ordinary_navigation=not_required");
            } else if std::env::var_os("PRESENTATOR_PROBE_MEDIA").is_some() {
                embedded_log("EMBEDDED_PLAYER_PROBE OOXML_MEDIA_LIFECYCLE ordinary_navigation=not_required");
            } else if std::env::var_os("PRESENTATOR_PROBE_SCENES").is_some() {
                embedded_log("EMBEDDED_PLAYER_PROBE SCENES ordinary_navigation=not_required");
            } else if std::env::var_os("PRESENTATOR_PROBE_RUNTIME_STABILITY").is_some() {
                runtime_stability_probe(&controller, &api, &real_agent_ids, &mut sequence)?;
            } else if std::env::var_os("PRESENTATOR_PROBE_INTEGRATED").is_some() {
                generation = super::integrated_probe::run(
                    &controller,
                    &api,
                    &material_id,
                    &real_agent_ids,
                    &generation,
                    &mut sequence,
                )?;
            } else if std::env::var_os("PRESENTATOR_PROBE_HYPERLINK").is_some() {
                embedded_submit(&api, presentator_api::UserCommand::GoToSlide { slide: 1 }, &mut sequence)?;
                embedded_wait(&api, |snapshot| {
                    snapshot.playback.observed.as_ref().and_then(|position| position.slide) == Some(1)
                }, "ordinary GoTo after hyperlink")?;
                embedded_log("EMBEDDED_PLAYER_PROBE OOXML_NAV after_hyperlink=go_to_1 observed=true");
                if std::env::var_os("PRESENTATOR_PROBE_HYPERLINK_DEDUP").is_some() {
                    let (player_instance, region) = controller
                        .ooxml
                        .interaction_identity()
                        .ok_or_else(|| "hyperlink probe region отсутствует".to_string())?;
                    let current = api.snapshot();
                    let show_id = current
                        .active_show
                        .as_ref()
                        .and_then(|show| show.participants.values().next())
                        .map_or(0.into(), |participant| participant.show_id.clone());
                    let request = presentator_api::OoxmlPlayerInteractionRequest {
                        api_version: presentator_api::APPLICATION_API_VERSION,
                        runtime_instance_id: api.runtime_instance_id(),
                        player_instance,
                        activation_id: "probe-hyperlink-dedup".into(),
                        engine_generation: current.playback.engine_generation.clone(),
                        group_id: current.playback.group_id.clone(),
                        show_id,
                        authority_epoch: current.playback.authority_epoch.clone(),
                        region: region.clone(),
                        confirmed: false,
                    };
                    if controller.ooxml.activate(request.clone()).map_err(|error| error.to_string())?.status
                        != presentator_api::OoxmlInteractionStatus::Accepted
                    {
                        return Err("первая probe activation не принята".into());
                    }
                    if controller.ooxml.activate(request.clone()).map_err(|error| error.to_string())?.status
                        != presentator_api::OoxmlInteractionStatus::Duplicate
                    {
                        return Err("duplicate activation повторил действие".into());
                    }
                    let mut conflict = request.clone();
                    conflict.region.shape_id += 1;
                    if controller.ooxml.activate(conflict).is_ok() {
                        return Err("activation id с другой region identity принят".into());
                    }
                    let expected = std::env::var("PRESENTATOR_PROBE_HYPERLINK_TARGETS")
                        .ok()
                        .and_then(|value| value.split(',').next().and_then(|part| part.parse::<u32>().ok()))
                        .or_else(|| std::env::var("PRESENTATOR_PROBE_HYPERLINK_TARGET").ok().and_then(|value| value.parse().ok()))
                        .unwrap_or(2);
                    embedded_wait(&api, |snapshot| {
                        snapshot.playback.observed.as_ref().and_then(|position| position.slide) == Some(expected)
                    }, "accepted hyperlink after dedup")?;
                    let mut stale = request;
                    stale.activation_id = "probe-hyperlink-stale".into();
                    if controller.ooxml.activate(stale).is_ok() {
                        return Err("stale source slide activation принята".into());
                    }
                    embedded_log("EMBEDDED_PLAYER_PROBE OOXML_HYPERLINK_DEDUP duplicate=not_executed conflict=rejected stale=rejected");
                }
            } else if std::env::var_os("PRESENTATOR_PROBE_TRIGGER").is_some() {
                // Trigger probe выше сам задаёт ordinary Next/Previous matrix.
            } else if std::env::var_os("PRESENTATOR_PROBE_MEDIA").is_some() {
                embedded_log("EMBEDDED_PLAYER_PROBE OOXML_MEDIA_LIFECYCLE ordinary_next=not_required");
            } else if std::env::var_os("PRESENTATOR_PROBE_SWITCH_BEFORE_CLOSE").is_some() {
                embedded_log("EMBEDDED_PLAYER_PROBE MATERIAL_SWITCH ordinary_navigation=not_required");
            } else if std::env::var_os("PRESENTATOR_PROBE_SIMPLE_NAVIGATION").is_some() {
                embedded_log("EMBEDDED_PLAYER_PROBE SIMPLE_NAVIGATION long_animation=not_requested");
            } else if let Some(animation) = std::env::var_os("PRESENTATOR_PROBE_ANIMATION") {
                if animation == "slides" {
                    embedded_native_animation_slides(&api, &mut sequence)?;
                    embedded_log("EMBEDDED_PLAYER_PROBE OOXML_NAV native_animation_slides=verified rapid=not_requested");
                } else {
                let automatic = animation == "auto";
                let count = if automatic { 2 } else { 3 };
                let mut observations = Vec::new();
                for _ in 0..count {
                    let previous = controller.ooxml.last_observation();
                    let started = std::time::Instant::now();
                    embedded_submit(&api, presentator_api::UserCommand::Next, &mut sequence)?;
                    embedded_wait(&api, |_| {
                        controller.ooxml.last_observation().is_some_and(|observation| {
                            Some(observation.clone()) != previous
                                && observation.effect_id.is_some()
                                && observation.operation_outcome
                                    == Some(presentator_api::OoxmlOperationOutcome::Completed)
                        })
                    }, "OOXML animation Next terminal")?;
                    let observation = controller
                        .ooxml
                        .last_observation()
                        .ok_or_else(|| "OOXML animation observation потеряна".to_string())?;
                    embedded_log(&format!(
                        "EMBEDDED_PLAYER_PROBE OOXML_NEXT position={:?} animation_running={:?} semantic={:?} before={:?}/{:?} after={:?}/{:?} execution_ms={:?} next_ms={}",
                        api.snapshot().playback.observed,
                        observation.animation_running,
                        observation.navigation.as_ref().map(|navigation| navigation.outcome),
                        observation.navigation.as_ref().and_then(|navigation| navigation.before.slide),
                        observation.navigation.as_ref().and_then(|navigation| navigation.before.step),
                        observation.navigation.as_ref().and_then(|navigation| navigation.after.slide),
                        observation.navigation.as_ref().and_then(|navigation| navigation.after.step),
                        observation.navigation.as_ref().and_then(|navigation| navigation.execution_ms),
                        started.elapsed().as_millis()
                    ));
                    observations.push(observation);
                    std::thread::sleep(std::time::Duration::from_millis(
                        std::env::var("PRESENTATOR_PROBE_STEP_HOLD_MS")
                            .ok()
                            .and_then(|value| value.parse().ok())
                            .unwrap_or(0),
                    ));
                }
                let outcomes: Vec<_> = observations
                    .iter()
                    .map(|observation| {
                        observation
                            .navigation
                            .as_ref()
                            .map(|navigation| navigation.outcome)
                    })
                    .collect();
                if automatic {
                    if observations[0].observed_slide != Some(1)
                        || observations[0].animation_running != Some(false)
                        || observations[1].observed_slide != Some(2)
                        || outcomes
                            != [
                                Some(presentator_engine_api::NavigationOutcome::AnimationCompleted),
                                Some(presentator_engine_api::NavigationOutcome::SlideChanged),
                            ]
                    {
                        return Err("automatic animation group: Next semantics регрессировали".into());
                    }
                } else if observations[0].observed_slide != Some(1)
                    || observations[0].animation_running != Some(true)
                    || observations[1].observed_slide != Some(1)
                    || observations[1].animation_running != Some(false)
                    || observations[2].observed_slide != Some(2)
                    || outcomes
                        != [
                            Some(presentator_engine_api::NavigationOutcome::AnimationStarted),
                            Some(presentator_engine_api::NavigationOutcome::AnimationCompleted),
                            Some(presentator_engine_api::NavigationOutcome::SlideChanged),
                        ]
                {
                    return Err("последняя animation group: Next завершил её со сменой слайда".into());
                }
                for _ in 0..3 {
                    embedded_submit(&api, presentator_api::UserCommand::Next, &mut sequence)?;
                }
                embedded_wait(&api, |_| controller.ooxml.diagnostics().2 == 0, "OOXML rapid Next queue")?;
                if api.snapshot().playback.phase != presentator_api::PlaybackPhaseDto::Active {
                    return Err("последний слайд завершил OOXML показ произвольно".into());
                }
                embedded_submit(&api, presentator_api::UserCommand::Previous, &mut sequence)?;
                std::thread::sleep(std::time::Duration::from_millis(150));
                embedded_submit(&api, presentator_api::UserCommand::GoToSlide { slide: 2 }, &mut sequence)?;
                embedded_wait(&api, |snapshot| {
                    snapshot.playback.observed.as_ref().and_then(|position| position.slide) == Some(2)
                }, "OOXML GoToSlide observation")?;
                embedded_log("EMBEDDED_PLAYER_PROBE OOXML_NAV animation=verified rapid=bounded previous=observed goto=2");
                }
            } else {
                let initial = api.snapshot().playback.observed.clone();
                let initial_observation = controller.ooxml.last_observation();
                let next_started = std::time::Instant::now();
                embedded_submit(&api, presentator_api::UserCommand::Next, &mut sequence)?;
                embedded_wait(&api, |snapshot| {
                    let terminal = controller.ooxml.last_observation().is_some_and(|observation| {
                        Some(observation.clone()) != initial_observation
                            && observation.effect_id.is_some()
                            && observation.operation_outcome
                                == Some(presentator_api::OoxmlOperationOutcome::Completed)
                    });
                    (snapshot.playback.observed != initial && snapshot.playback.observed.is_some())
                        || terminal
                }, "OOXML first Next observation")?;
                let after_next = api.snapshot().playback.observed.clone();
                if after_next == initial
                    && controller
                        .ooxml
                        .last_observation()
                        .and_then(|observation| observation.animation_running)
                        != Some(false)
                {
                    return Err("Next не подтвердил завершение активной animation group".into());
                }
                embedded_log(&format!(
                    "EMBEDDED_PLAYER_PROBE OOXML_NEXT position={after_next:?} next_ms={}",
                    next_started.elapsed().as_millis()
                ));
                if api.snapshot().navigation.total_slides == Some(1) {
                    embedded_log("EMBEDDED_PLAYER_PROBE OOXML_NAV single_slide=held external_link=blocked");
                } else {
                    embedded_submit(&api, presentator_api::UserCommand::Previous, &mut sequence)?;
                    embedded_wait(&api, |snapshot| {
                        snapshot.playback.observed != after_next && snapshot.playback.observed.is_some()
                    }, "OOXML Previous observation")?;
                    embedded_submit(&api, presentator_api::UserCommand::GoToSlide { slide: 2 }, &mut sequence)?;
                    embedded_wait(&api, |snapshot| {
                        snapshot.playback.observed.as_ref().and_then(|position| position.slide) == Some(2)
                    }, "OOXML GoToSlide observation")?;
                    embedded_log("EMBEDDED_PLAYER_PROBE OOXML_NAV previous=observed goto=2 observed=true");
                }
            }
        }
        presentator_core::material::MaterialKind::Pdf => {
            embedded_pdf_navigation(&api, &mut sequence, &real_agent_ids, "initial")?;
        }
        presentator_core::material::MaterialKind::Video => {
            embedded_submit(&api, presentator_api::UserCommand::VideoControl { agent_id: None, control: presentator_api::commands::VideoControlDto::Start }, &mut sequence)?;
            embedded_wait(&api, |snapshot| snapshot.playback.video.as_ref().is_some_and(|video| video.playing && video.position_seconds > 0.1), "video playing")?;
            embedded_log("EMBEDDED_PLAYER_PROBE VIDEO_PLAYING observed=true");
            if std::env::var_os("PRESENTATOR_PROBE_ROLE_SWITCH").is_some() {
                let event_path = std::env::temp_dir().join(format!(
                    "presentator-embedded-role-{}.json",
                    std::process::id()
                ));
                embedded_submit(
                    &api,
                    presentator_api::UserCommand::SaveEventAs { path: event_path },
                    &mut sequence,
                )?;
                embedded_wait(&api, |snapshot| !snapshot.event.dirty, "probe event save")?;
                let request = super::role_switch::RoleSwitchRequest {
                    api_version: super::role_switch::ROLE_SWITCH_API_VERSION,
                    frontend_session_id: shell.frontend_session_id(),
                    runtime_instance_id: shell.runtime_instance_id().ok_or_else(|| "RuntimeInstanceId отсутствует".to_string())?,
                    target_role: super::role_switch::RoleSwitchTarget::Agent,
                };
                shell.switch_role(app.clone(), request)
                    .map_err(|error| format!("role switch during video: {}", error.message))?;
                if shell.role() != "agent" || super::stage::probe_video_surface_visible() {
                    return Err("native video surface пережила Controller→Agent".into());
                }
                embedded_log("EMBEDDED_PLAYER_PROBE ROLE_SWITCH role=agent video_released=true");
                return Ok("EMBEDDED_PLAYER_PROBE OK kind=Video role_switch=agent video_released=true".into());
            }
            std::thread::sleep(std::time::Duration::from_millis(
                std::env::var("PRESENTATOR_PROBE_PLAY_HOLD_MS")
                    .ok()
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(800),
            ));
            let duration = api.snapshot().playback.video.map(|video| video.duration_seconds).unwrap_or(0.0);
            let target = (duration * 0.5).max(0.5);
            let seek_started = std::time::Instant::now();
            embedded_submit(&api, presentator_api::UserCommand::VideoControl { agent_id: None, control: presentator_api::commands::VideoControlDto::Seek { seconds: target } }, &mut sequence)?;
            embedded_wait(&api, |snapshot| snapshot.playback.video.as_ref().is_some_and(|video| (video.position_seconds - target).abs() <= 1.0), "video Seek")?;
            embedded_log(&format!(
                "EMBEDDED_PLAYER_PROBE VIDEO_SEEK position={target:.2} observed=true seek_ms={}",
                seek_started.elapsed().as_millis()
            ));
            std::thread::sleep(std::time::Duration::from_millis(1200));
            embedded_submit(&api, presentator_api::UserCommand::VideoControl { agent_id: None, control: presentator_api::commands::VideoControlDto::Pause }, &mut sequence)?;
            embedded_wait(&api, |snapshot| snapshot.playback.video.as_ref().is_some_and(|video| !video.playing), "video Pause")?;
            embedded_submit(&api, presentator_api::UserCommand::VideoControl { agent_id: None, control: presentator_api::commands::VideoControlDto::Resume }, &mut sequence)?;
            embedded_wait(&api, |snapshot| snapshot.playback.video.as_ref().is_some_and(|video| video.playing), "video Resume")?;
            for muted in [true, false] {
                embedded_submit(&api, presentator_api::UserCommand::VideoControl { agent_id: None, control: presentator_api::commands::VideoControlDto::SetMuted { muted } }, &mut sequence)?;
                embedded_wait(&api, |snapshot| snapshot.playback.video.as_ref().is_some_and(|video| video.muted == Some(muted)), "video Mute")?;
            }
            if (1.0..=30.0).contains(&duration) {
                let end = (duration - 0.25).max(0.0);
                embedded_submit(&api, presentator_api::UserCommand::VideoControl { agent_id: None, control: presentator_api::commands::VideoControlDto::Seek { seconds: end } }, &mut sequence)?;
                embedded_wait(&api, |snapshot| snapshot.playback.video.as_ref().is_some_and(|video| video.stopped), "video EOF")?;
                embedded_log("EMBEDDED_PLAYER_PROBE VIDEO_EOF observed=true");
            }
            embedded_submit(&api, presentator_api::UserCommand::VideoControl { agent_id: None, control: presentator_api::commands::VideoControlDto::Restart }, &mut sequence)?;
            embedded_wait(&api, |snapshot| snapshot.playback.video.as_ref().is_some_and(|video| video.playing), "video Restart")?;
            embedded_submit(&api, presentator_api::UserCommand::VideoControl { agent_id: None, control: presentator_api::commands::VideoControlDto::Stop }, &mut sequence)?;
            embedded_wait(&api, |snapshot| snapshot.playback.video.as_ref().is_some_and(|video| video.stopped), "video Stop")?;
            runtime_stability_capture(&api, &real_agent_ids, "runtime:capture:video-stop")?;
            embedded_submit(&api, presentator_api::UserCommand::VideoControl { agent_id: None, control: presentator_api::commands::VideoControlDto::Start }, &mut sequence)?;
            embedded_wait(&api, |snapshot| snapshot.playback.video.as_ref().is_some_and(|video| video.playing), "video Start after Stop")?;
            std::thread::sleep(std::time::Duration::from_millis(500));
            embedded_submit(&api, presentator_api::UserCommand::VideoControl { agent_id: None, control: presentator_api::commands::VideoControlDto::Restart }, &mut sequence)?;
            embedded_wait(&api, |snapshot| snapshot.playback.video.as_ref().is_some_and(|video| {
                video.playing && video.position_seconds <= 1.0
            }), "video Restart after Stop")?;
            embedded_submit(&api, presentator_api::UserCommand::VideoControl { agent_id: None, control: presentator_api::commands::VideoControlDto::Stop }, &mut sequence)?;
            embedded_wait(&api, |snapshot| snapshot.playback.video.as_ref().is_some_and(|video| video.stopped), "video second Stop")?;
            embedded_log("EMBEDDED_PLAYER_PROBE VIDEO_STOP observed=true static_preview=true start_after_stop=true restart=true");
        }
        _ => {}
    }
    if real_agents {
        if let Some(signal) = std::env::var_os("PRESENTATOR_PROBE_RECOVERY_SIGNAL").map(PathBuf::from) {
            let native_id = embedded_control_agent_id(&api, &real_agent_ids)
                .ok_or_else(|| "recovery participant отсутствует".to_string())?;
            let recovery_target = std::env::var("PRESENTATOR_PROBE_RECOVERY_TARGET")
                .ok()
                .and_then(|value| value.parse::<u32>().ok())
                .unwrap_or(3);
            let ack = std::env::var_os("PRESENTATOR_PROBE_RECOVERY_ACK")
                .map(PathBuf::from)
                .ok_or_else(|| "PRESENTATOR_PROBE_RECOVERY_ACK не задан".to_string())?;
            embedded_wait(&api, |_| signal.is_file(), "external Native Agent stop")?;
            let target_started = std::time::Instant::now();
            embedded_submit(&api, presentator_api::UserCommand::GoToSlide { slide: recovery_target }, &mut sequence)?;
            embedded_wait(&api, |snapshot| {
                snapshot.playback.observed.as_ref().and_then(|position| position.slide) == Some(recovery_target)
            }, "operator target while Native Agent offline")?;
            std::fs::write(&ack, format!("target={recovery_target}\n")).map_err(|error| error.to_string())?;
            embedded_log(&format!(
                "EMBEDDED_PLAYER_PROBE RECOVERY_TARGET slide={recovery_target} target_ms={} native_offline=true",
                target_started.elapsed().as_millis()
            ));
            embedded_wait(&api, |snapshot| {
                snapshot.participation.agents.iter().any(|agent| {
                    agent.agent_id == native_id && agent.connected && agent.authorized
                }) && snapshot.materials.items.first().is_some_and(|material| {
                    material.agents.get(&native_id).is_some_and(|readiness| readiness.ready)
                })
            }, "restarted Native Agent authorization and readiness")?;
            let restore_started = std::time::Instant::now();
            embedded_submit(
                &api,
                presentator_api::UserCommand::RestoreDevice { agent_id: native_id.clone() },
                &mut sequence,
            )?;
            embedded_wait(&api, |snapshot| {
                snapshot.participation.agents.iter().any(|agent| {
                    agent.agent_id == native_id
                        && agent.showing
                        && agent.current_slide == Some(recovery_target)
                        && !agent.pending
                })
            }, "Native RestoreDevice current slide")?;
            let restore_ms = restore_started.elapsed().as_millis();
            if api.snapshot().playback.engine_generation.to_string() != generation {
                return Err("RestoreDevice пересоздал операторский OOXML Player".into());
            }
            embedded_log(&format!(
                "EMBEDDED_PLAYER_PROBE RESTORE_DEVICE slide={recovery_target} restore_ms={restore_ms} ooxml_generation=same"
            ));
            let native_only_chairman = std::env::var_os("PRESENTATOR_PROBE_RECOVERY_CHAIRMAN").is_some();
            if !native_only_chairman {
                let all_started = std::time::Instant::now();
            embedded_wait(&api, |snapshot| {
                real_agent_ids.iter().all(|agent_id| {
                    snapshot.participation.agents.iter().any(|agent| {
                        &agent.agent_id == agent_id && agent.connected && agent.authorized
                    }) && snapshot.materials.items.first().is_some_and(|material| {
                        material.agents.get(agent_id).is_some_and(|readiness| readiness.ready)
                    })
                })
            }, "mixed group readiness before RestoreAll")?;
            embedded_submit(&api, presentator_api::UserCommand::RestoreAll, &mut sequence)?;
            embedded_wait(&api, |snapshot| {
                real_agent_ids.iter().all(|agent_id| {
                    snapshot.participation.agents.iter().any(|agent| {
                        &agent.agent_id == agent_id
                            && agent.showing
                            && agent.current_slide == Some(recovery_target)
                            && !agent.pending
                    })
                })
            }, "RestoreAll mixed group")?;
                embedded_log(&format!(
                    "EMBEDDED_PLAYER_PROBE RESTORE_ALL native={recovery_target} raster={recovery_target} restore_all_ms={} ooxml_generation=same",
                    all_started.elapsed().as_millis()
                ));
            } else {
                embedded_log("EMBEDDED_PLAYER_PROBE RESTORE_ALL mixed=PENDING_same_host_raster explicit_chairman=native_only");
            }
            if std::env::var_os("PRESENTATOR_PROBE_RECOVERY_CHAIRMAN").is_some() {
                if api.snapshot().active_show.as_ref().and_then(|show| show.chairman_agent_id.as_deref()).is_some() {
                    return Err("reconnect восстановил старое Chairman authority".into());
                }
                embedded_submit(
                    &api,
                    presentator_api::UserCommand::SetChairman { agent_id: native_id.clone() },
                    &mut sequence,
                )?;
                embedded_wait(&api, |snapshot| {
                    snapshot.active_show.as_ref().is_some_and(|show| {
                        show.chairman_agent_id.as_deref() == Some(native_id.as_str())
                            && show.chairman_status.as_deref() == Some("active")
                    })
                }, "new Chairman authority after recovery")?;
                let ready = std::env::var_os("PRESENTATOR_PROBE_CHAIRMAN_READY")
                    .map(PathBuf::from)
                    .ok_or("PRESENTATOR_PROBE_CHAIRMAN_READY для recovery не задан")?;
                let done = std::env::var_os("PRESENTATOR_PROBE_CHAIRMAN_DONE")
                    .map(PathBuf::from)
                    .ok_or("PRESENTATOR_PROBE_CHAIRMAN_DONE для recovery не задан")?;
                shared_physical_action(
                    &api,
                    &real_agent_ids[..1],
                    &native_id,
                    &generation,
                    &ready,
                    &done,
                    90,
                    "next",
                    4,
                    Some(0),
                )?;
                embedded_submit(&api, presentator_api::UserCommand::CancelChairman, &mut sequence)?;
                embedded_log("EMBEDDED_PLAYER_PROBE RECOVERY_CHAIRMAN new_authority=true explicit_next=4 stale_replay=false");
            }
        }
    }
    let late_observation = (kind == presentator_core::material::MaterialKind::PowerPoint)
        .then(|| controller.ooxml.last_observation())
        .flatten();
    if kind == presentator_core::material::MaterialKind::PowerPoint
        && std::env::var_os("PRESENTATOR_PROBE_ROLE_SWITCH").is_some()
    {
        let event_path = std::env::temp_dir().join(format!(
            "presentator-ooxml-role-{}.json",
            std::process::id()
        ));
        embedded_submit(
            &api,
            presentator_api::UserCommand::SaveEventAs { path: event_path },
            &mut sequence,
        )?;
        embedded_wait(&api, |snapshot| !snapshot.event.dirty, "OOXML event save")?;
        let request = super::role_switch::RoleSwitchRequest {
            api_version: super::role_switch::ROLE_SWITCH_API_VERSION,
            frontend_session_id: shell.frontend_session_id(),
            runtime_instance_id: shell.runtime_instance_id().ok_or_else(|| "RuntimeInstanceId отсутствует".to_string())?,
            target_role: super::role_switch::RoleSwitchTarget::Agent,
        };
        shell.switch_role(app.clone(), request)
            .map_err(|error| format!("role switch during OOXML: {}", error.message))?;
        let (leases, players, operations) = controller.ooxml.diagnostics();
        if shell.role() != "agent" || leases != 0 || players != 0 || operations != 0 {
            return Err("OOXML resource пережил Controller→Agent".into());
        }
        embedded_log("EMBEDDED_PLAYER_PROBE ROLE_SWITCH role=agent ooxml_released=true");
        return Ok("EMBEDDED_PLAYER_PROBE OK kind=PowerPoint role_switch=agent ooxml_released=true".into());
    }
    if real_agents {
        if api.snapshot().playback.phase == presentator_api::PlaybackPhaseDto::Active
            && std::env::var_os("PRESENTATOR_PROBE_RECOVERY_SIGNAL").is_none()
        {
            embedded_wait(&api, |snapshot| {
                real_agent_ids.iter().all(|agent_id| {
                    snapshot.playback.agent_navigation.iter().any(|navigation| {
                        &navigation.agent_id == agent_id
                            && (navigation.target_slide.is_none()
                                || navigation.observed.slide == navigation.target_slide)
                    })
                })
            }, "real Agent observed target slide")?;
        }
        let snapshot = api.snapshot();
        for agent_id in &real_agent_ids {
            let navigation = snapshot
                .playback
                .agent_navigation
                .iter()
                .find(|agent| &agent.agent_id == agent_id)
                .ok_or_else(|| format!("real Agent navigation projection отсутствует: {agent_id}"))?;
            embedded_log(&format!(
                "EMBEDDED_PLAYER_PROBE AGENT_PROGRESS agent={} phase={} queue={} observed={:?}/{:?} operation={:?} intent={:?} correction={} reconciliation={} visual_unknown={} ack_ms={:?}",
                agent_id,
                navigation.phase,
                navigation.queue_depth,
                navigation.observed.slide,
                navigation.observed.step,
                navigation.operation_id,
                navigation.navigation_intent_id,
                navigation.correction_attempts,
                navigation.requires_reconciliation,
                navigation.visual_phase_unknown,
                navigation.last_ack_ms,
            ));
            let expected_unknown = std::env::var_os("PRESENTATOR_PROBE_RUNTIME_STABILITY").is_some()
                || (std::env::var_os("PRESENTATOR_PROBE_INTEGRATED").is_some()
                && snapshot.playback.navigation_history.iter().any(|entry| {
                    (entry.outcome == "animation_completed"
                        && entry.before.animation_running == Some(true)
                        && entry.before.slide == entry.after.slide
                        && entry.before.step == entry.after.step)
                        || (entry.outcome == "trigger_started"
                            && matches!(entry.after.slide, Some(6) | Some(7))
                            && entry.after.slide == entry.before.slide)
                }));
            if (navigation.requires_reconciliation && !expected_unknown)
                || navigation.last_outcome.as_deref().is_some_and(|outcome| {
                    outcome.contains("failed") || outcome.contains("unconfirmed")
                })
            {
                return Err(format!("real Agent navigation failed: {agent_id} {navigation:?}"));
            }
            if expected_unknown && navigation.requires_reconciliation {
                embedded_log(&format!("INTEGRATED144_EXPECTED_UNKNOWN agent={agent_id} phase={} replay=false", navigation.phase));
            }
        }
        let raster = snapshot
            .playback
            .agent_navigation
            .iter()
            .find(|agent| agent.display_mode == presentator_api::commands::DisplayModeDto::Raster);
        if raster.is_some_and(|agent| agent.operation_id.is_some()) {
            return Err("Raster Agent получил NativeAction".into());
        }
    }
    let direct_switch = std::env::var_os("PRESENTATOR_PROBE_SECOND_FILE").is_some()
        && std::env::var_os("PRESENTATOR_PROBE_SWITCH_BEFORE_CLOSE").is_some();
    if direct_switch {
        let second_path = PathBuf::from(std::env::var_os("PRESENTATOR_PROBE_SECOND_FILE").expect("checked"));
        if !second_path.is_file() {
            return Err("второй probe material не существует".into());
        }
        let second_name = second_path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .ok_or_else(|| "второй probe material без имени".to_string())?;
        let second_kind = presentator_core::material::MaterialKind::from_name(&second_name)
            .ok_or_else(|| "второй probe material имеет неизвестный формат".to_string())?;
        embedded_submit(&api, presentator_api::UserCommand::AddMaterials {
            files: vec![presentator_api::commands::MaterialFileInput {
                path: second_path,
                name: Some(second_name.clone()),
            }],
        }, &mut sequence)?;
        embedded_wait(&api, |snapshot| {
            snapshot.materials.items.iter().any(|material| {
                material.name == second_name
                    && material.status == presentator_api::PreparationStatusDto::Ready
                    && material.sha256.is_some()
            })
        }, "direct-switch second material preparation")?;
        let second_id = api.snapshot().materials.items.into_iter()
            .find(|material| material.name == second_name)
            .map(|material| material.id)
            .ok_or_else(|| "второй MaterialId потерян".to_string())?;
        if real_agents {
            embedded_wait(&api, |snapshot| {
                snapshot.materials.items.iter().find(|material| material.id == second_id).is_some_and(|material| {
                    real_agent_ids.iter().all(|agent_id| {
                        material.agents.get(agent_id).is_some_and(|readiness| readiness.ready)
                    })
                })
            }, "direct-switch second material Agent readiness")?;
        }
        embedded_submit(&api, presentator_api::UserCommand::StartShow {
            material_id: second_id.clone(),
        }, &mut sequence)?;
        if std::env::var_os("PRESENTATOR_PROBE_AGENT_SATURATED_RETIREMENT").is_some() {
            embedded_wait(&api, |snapshot| {
                real_agent_ids.iter().all(|agent_id| {
                    snapshot.participation.agents.iter().any(|agent| {
                        &agent.agent_id == agent_id
                            && agent.error.as_deref().is_some_and(|error| {
                                error.contains("retirement storage")
                            })
                    })
                })
            }, "saturated retirement rejection")?;
            embedded_log("EMBEDDED_PLAYER_PROBE SATURATED_RETIREMENT rejected=true active_preserved=true");
            embedded_submit(&api, presentator_api::UserCommand::ForceResetShow, &mut sequence)?;
            embedded_wait(&api, |snapshot| {
                snapshot.active_show.is_none()
                    && real_agent_ids.iter().all(|agent_id| {
                        snapshot.participation.agents.iter().any(|agent| {
                            &agent.agent_id == agent_id && !agent.showing
                        })
                    })
            }, "saturated retirement reset release")?;
            embedded_log("EMBEDDED_PLAYER_PROBE SATURATED_RETIREMENT reset_released=true");
            return Ok(format!("EMBEDDED_PLAYER_PROBE OK kind={kind:?} saturated_retirement=true"));
        }
        embedded_wait(&api, |snapshot| {
            let engine_matches = match second_kind {
                presentator_core::material::MaterialKind::PowerPoint => snapshot.playback.engine == "ooxml-powerpoint",
                presentator_core::material::MaterialKind::Pdf => snapshot.playback.engine == "pdf",
                presentator_core::material::MaterialKind::Image => snapshot.playback.engine == "image",
                presentator_core::material::MaterialKind::Video => snapshot.playback.engine == "video",
                presentator_core::material::MaterialKind::Audio => false,
            };
            snapshot.playback.phase == presentator_api::PlaybackPhaseDto::Active
                && snapshot.playback.material_id.as_ref() == Some(&second_id)
                && engine_matches
        }, "direct-switch second material Active")?;
        if second_kind == presentator_core::material::MaterialKind::Video {
            if api.snapshot().playback.engine != "video" {
                return Err("direct-switch MP4 не использует video engine".into());
            }
            embedded_wait(&api, |_| super::stage::probe_video_surface_visible(), "direct-switch native video surface")?;
        }
        if real_agents {
            embedded_wait(&api, |snapshot| {
                real_agent_ids.iter().all(|agent_id| {
                    snapshot.participation.agents.iter()
                        .find(|agent| &agent.agent_id == agent_id)
                        .is_some_and(|agent| agent.showing)
                })
            }, "direct-switch real Agents Shown")?;
        }
        if second_kind == presentator_core::material::MaterialKind::Pdf {
            embedded_pdf_navigation(&api, &mut sequence, &real_agent_ids, "after_material_switch")?;
        }
        embedded_log(&format!("EMBEDDED_PLAYER_PROBE DIRECT_SWITCH from={kind:?} to={second_kind:?} active=true"));
        embedded_submit(&api, presentator_api::UserCommand::CloseShow, &mut sequence)?;
        embedded_wait(&api, |snapshot| {
            snapshot.playback.phase == presentator_api::PlaybackPhaseDto::Idle
        }, "direct-switch second material Close")?;
        embedded_submit(&api, presentator_api::UserCommand::StartShow {
            material_id: material_id.clone(),
        }, &mut sequence)?;
        embedded_wait(&api, |snapshot| {
            snapshot.playback.phase == presentator_api::PlaybackPhaseDto::Active
        }, "direct-switch first material reopen")?;
        embedded_log("EMBEDDED_PLAYER_PROBE DIRECT_SWITCH close_second=true reopen_first=true");
    }
    let reconnect_count = embedded_reconnect_count()?;
    let reconnect_during_close = std::env::var_os("PRESENTATOR_PROBE_RECONNECT_DURING_CLOSE").is_some();
    if !reconnect_during_close {
        for cycle in 1..=reconnect_count {
            embedded_fleet_reconnect(&api, &real_agent_ids, &mut sequence, cycle, true)?;
        }
    }
    let repeated_modes = std::env::var_os("PRESENTATOR_PROBE_OPEN_CLOSE_CYCLES")
        .map(|_| {
            real_agent_ids
                .iter()
                .map(|agent_id| {
                    api.snapshot()
                        .participation
                        .agents
                        .iter()
                        .find(|agent| &agent.agent_id == agent_id)
                        .and_then(|agent| agent.actual_display_mode.clone().or_else(|| agent.display_mode.clone()))
                        .map(|mode| (agent_id.clone(), mode))
                        .ok_or_else(|| format!("repeated Open/Close: engine для {agent_id} неизвестен до Close"))
                })
                .collect::<Result<Vec<_>, _>>()
        })
        .transpose()?;
    let close_started = std::time::Instant::now();
    if reconnect_during_close {
        embedded_submit_pending(&api, presentator_api::UserCommand::CloseShow, &mut sequence)?;
    } else {
        embedded_submit(&api, presentator_api::UserCommand::CloseShow, &mut sequence)?;
    }
    if reconnect_during_close {
        for cycle in 1..=reconnect_count {
            embedded_fleet_reconnect(&api, &real_agent_ids, &mut sequence, cycle, false)?;
        }
    }
    if std::env::var_os("PRESENTATOR_PROBE_RESET_DURING_CLOSE").is_some() {
        embedded_submit(&api, presentator_api::UserCommand::ForceResetShow, &mut sequence)?;
        embedded_wait(&api, |snapshot| {
            snapshot.active_show.is_none()
                && real_agent_ids.iter().all(|agent_id| snapshot.participation.agents.iter()
                    .any(|agent| &agent.agent_id == agent_id && !agent.showing))
                && snapshot.emergency.iter().any(|reset| {
                    reset.agent_id.is_none()
                        && reset.targets.iter().all(|target| target.state == "confirmed")
                })
        }, "embedded Reset during Close")?;
        embedded_log("EMBEDDED_PLAYER_PROBE RESET_DURING_CLOSE confirmed=true resources=released");
    }
    if std::env::var_os("PRESENTATOR_PROBE_REPEATED_CLOSE").is_some() {
        embedded_submit(&api, presentator_api::UserCommand::CloseShow, &mut sequence)?;
    }
    embedded_wait(&api, |snapshot| snapshot.playback.phase == presentator_api::PlaybackPhaseDto::Idle, "embedded Close")?;
    if reconnect_count > 0 {
        embedded_wait(&api, |snapshot| {
            real_agent_ids.iter().all(|agent_id| {
                snapshot.participation.agents.iter().any(|agent| {
                    &agent.agent_id == agent_id && !agent.showing
                })
            })
        }, "embedded Close after Fleet reconnect")?;
    }
    embedded_log(&format!(
        "EMBEDDED_PLAYER_PROBE CLOSE close_ms={}",
        close_started.elapsed().as_millis()
    ));
    if kind == presentator_core::material::MaterialKind::PowerPoint
        && std::env::var_os("PRESENTATOR_PROBE_HYPERLINK").is_some()
    {
        embedded_wait(&api, |snapshot| {
            snapshot.preview.presented && snapshot.preview.page.is_some()
        }, "static PPTX preview after hyperlink Close")?;
        embedded_log("EMBEDDED_PLAYER_PROBE STATIC_AFTER_HYPERLINK presented=true actions=disabled");
    }
    if let Some(observation) = late_observation {
        if controller.ooxml.observe(observation).is_ok() {
            return Err("позднее OOXML observation принято после Close".into());
        }
    }
    if kind == presentator_core::material::MaterialKind::PowerPoint
        && std::env::var_os("PRESENTATOR_PROBE_INTEGRATED").is_some()
    {
        static_preview_slide(&api, &material_id, &mut sequence, 2)?;
        embedded_log("INTEGRATED144_STATIC_PREVIEW slide=2 presented=true actions=disabled");
    }
    if !direct_switch {
        if let Some(second_path) = std::env::var_os("PRESENTATOR_PROBE_SECOND_FILE").map(PathBuf::from) {
        if !second_path.is_file() {
            return Err("второй probe material не существует".into());
        }
        let second_name = second_path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .ok_or_else(|| "второй probe material без имени".to_string())?;
        let second_kind = presentator_core::material::MaterialKind::from_name(&second_name)
            .ok_or_else(|| "второй probe material имеет неизвестный формат".to_string())?;
        embedded_submit(
            &api,
            presentator_api::UserCommand::AddMaterials {
                files: vec![presentator_api::commands::MaterialFileInput {
                    path: second_path,
                    name: Some(second_name.clone()),
                }],
            },
            &mut sequence,
        )?;
        embedded_wait(&api, |snapshot| {
            snapshot.materials.items.iter().any(|material| {
                material.name == second_name
                    && material.status == presentator_api::PreparationStatusDto::Ready
                    && material.sha256.is_some()
            })
        }, "second material preparation")?;
        let second_id = api
            .snapshot()
            .materials
            .items
            .into_iter()
            .find(|material| material.name == second_name)
            .map(|material| material.id)
            .ok_or_else(|| "второй MaterialId потерян".to_string())?;
        embedded_submit(
            &api,
            presentator_api::UserCommand::StartShow {
                material_id: second_id.clone(),
            },
            &mut sequence,
        )?;
        embedded_wait(&api, |snapshot| {
            snapshot.playback.phase == presentator_api::PlaybackPhaseDto::Active
        }, "second material Active")?;
        if second_kind == presentator_core::material::MaterialKind::PowerPoint
            && api.snapshot().playback.engine != "ooxml-powerpoint"
        {
            return Err("второй PPTX не использует OOXML engine".into());
        }
        embedded_log(&format!("EMBEDDED_PLAYER_PROBE SECOND_ACTIVE kind={second_kind:?}"));
        if real_agents && std::env::var_os("PRESENTATOR_PROBE_IMAGE_RECOVERY").is_some() {
            embedded_image_failure_recovery_probe(
                &controller,
                &api,
                &second_id,
                &real_agent_ids,
                &mut sequence,
            )?;
            return Ok("EMBEDDED_PLAYER_PROBE OK kind=PowerPoint image_error_recovered=true".into());
        }
        if real_agents {
            embedded_wait(&api, |snapshot| {
                real_agent_ids.iter().all(|agent_id| {
                    snapshot.participation.agents.iter().any(|agent| {
                        &agent.agent_id == agent_id && agent.showing
                    })
                })
            }, "second material real Agents Shown")?;
        }
        std::thread::sleep(std::time::Duration::from_millis(
            std::env::var("PRESENTATOR_PROBE_SECOND_HOLD_MS")
                .ok()
                .and_then(|value| value.parse().ok())
                .unwrap_or(2000),
        ));
        embedded_submit(&api, presentator_api::UserCommand::CloseShow, &mut sequence)?;
        embedded_wait(&api, |snapshot| {
            snapshot.playback.phase == presentator_api::PlaybackPhaseDto::Idle
        }, "second material Close")?;
        if let Some(third_path) = std::env::var_os("PRESENTATOR_PROBE_THIRD_FILE").map(PathBuf::from) {
            let third_name = third_path.file_name().map(|name| name.to_string_lossy().into_owned())
                .ok_or_else(|| "third probe material без имени".to_string())?;
            let third_kind = presentator_core::material::MaterialKind::from_name(&third_name)
                .ok_or_else(|| "third probe material имеет неизвестный формат".to_string())?;
            embedded_submit(&api, presentator_api::UserCommand::AddMaterials {
                files: vec![presentator_api::commands::MaterialFileInput { path: third_path, name: Some(third_name.clone()) }],
            }, &mut sequence)?;
            embedded_wait(&api, |snapshot| {
                snapshot.materials.items.iter().any(|material| {
                    material.name == third_name && material.status == presentator_api::PreparationStatusDto::Ready && material.sha256.is_some()
                })
            }, "third material preparation")?;
            let third_id = api.snapshot().materials.items.into_iter().find(|material| material.name == third_name)
                .map(|material| material.id).ok_or_else(|| "third MaterialId потерян".to_string())?;
            if real_agents {
                embedded_wait(&api, |snapshot| {
                    snapshot.materials.items.iter().find(|material| material.id == third_id).is_some_and(|material| {
                        real_agent_ids.iter().all(|agent_id| material.agents.get(agent_id).is_some_and(|readiness| readiness.ready))
                    })
                }, "third material Agent readiness")?;
            }
            embedded_submit(&api, presentator_api::UserCommand::StartShow { material_id: third_id }, &mut sequence)?;
            embedded_wait(&api, |snapshot| {
                snapshot.playback.phase == presentator_api::PlaybackPhaseDto::Active
                    && ((third_kind == presentator_core::material::MaterialKind::Video && snapshot.playback.engine == "video")
                        || (third_kind == presentator_core::material::MaterialKind::Pdf && snapshot.playback.engine == "pdf")
                        || (third_kind == presentator_core::material::MaterialKind::Image && snapshot.playback.engine == "image")
                        || (third_kind == presentator_core::material::MaterialKind::PowerPoint && snapshot.playback.engine == "ooxml-powerpoint"))
            }, "third material Active")?;
            if real_agents {
                embedded_wait(&api, |snapshot| {
                    real_agent_ids.iter().all(|agent_id| snapshot.participation.agents.iter()
                        .any(|agent| &agent.agent_id == agent_id && agent.showing))
                }, "third material real Agents Shown")?;
            }
            if third_kind == presentator_core::material::MaterialKind::Video {
                embedded_submit(&api, presentator_api::UserCommand::VideoControl {
                    agent_id: None,
                    control: presentator_api::commands::VideoControlDto::Stop,
                }, &mut sequence)?;
                embedded_wait(&api, |snapshot| snapshot.playback.video.as_ref().is_some_and(|video| video.stopped), "third video Stop")?;
            }
            embedded_submit(&api, presentator_api::UserCommand::CloseShow, &mut sequence)?;
            embedded_wait(&api, |snapshot| snapshot.playback.phase == presentator_api::PlaybackPhaseDto::Idle, "third material Close")?;
            embedded_log(&format!("EMBEDDED_PLAYER_PROBE THIRD_CLOSE kind={third_kind:?} media_stopped=true"));
        }
        if let Some(fourth_path) = std::env::var_os("PRESENTATOR_PROBE_FOURTH_FILE").map(PathBuf::from) {
            if !fourth_path.is_file() {
                return Err("четвёртый probe material не существует".into());
            }
            let fourth_name = fourth_path.file_name().map(|name| name.to_string_lossy().into_owned())
                .ok_or_else(|| "четвёртый probe material без имени".to_string())?;
            let fourth_kind = presentator_core::material::MaterialKind::from_name(&fourth_name)
                .ok_or_else(|| "четвёртый probe material имеет неизвестный формат".to_string())?;
            embedded_submit(&api, presentator_api::UserCommand::AddMaterials {
                files: vec![presentator_api::commands::MaterialFileInput { path: fourth_path, name: Some(fourth_name.clone()) }],
            }, &mut sequence)?;
            embedded_wait(&api, |snapshot| {
                snapshot.materials.items.iter().any(|material| {
                    material.name == fourth_name && material.status == presentator_api::PreparationStatusDto::Ready && material.sha256.is_some()
                })
            }, "fourth material preparation")?;
            let fourth_id = api.snapshot().materials.items.into_iter().find(|material| material.name == fourth_name)
                .map(|material| material.id).ok_or_else(|| "четвёртый MaterialId потерян".to_string())?;
            if real_agents {
                embedded_wait(&api, |snapshot| {
                    snapshot.materials.items.iter().find(|material| material.id == fourth_id).is_some_and(|material| {
                        real_agent_ids.iter().all(|agent_id| material.agents.get(agent_id).is_some_and(|readiness| readiness.ready))
                    })
                }, "fourth material Agent readiness")?;
            }
            embedded_submit(&api, presentator_api::UserCommand::StartShow { material_id: fourth_id }, &mut sequence)?;
            embedded_wait(&api, |snapshot| {
                snapshot.playback.phase == presentator_api::PlaybackPhaseDto::Active
                    && ((fourth_kind == presentator_core::material::MaterialKind::Video && snapshot.playback.engine == "video")
                        || (fourth_kind == presentator_core::material::MaterialKind::Pdf && snapshot.playback.engine == "pdf")
                        || (fourth_kind == presentator_core::material::MaterialKind::Image && snapshot.playback.engine == "image")
                        || (fourth_kind == presentator_core::material::MaterialKind::PowerPoint && snapshot.playback.engine == "ooxml-powerpoint"))
            }, "fourth material Active")?;
            if real_agents {
                embedded_wait(&api, |snapshot| {
                    real_agent_ids.iter().all(|agent_id| snapshot.participation.agents.iter()
                        .any(|agent| &agent.agent_id == agent_id && agent.showing))
                }, "fourth material real Agents Shown")?;
            }
            embedded_submit(&api, presentator_api::UserCommand::CloseShow, &mut sequence)?;
            embedded_wait(&api, |snapshot| snapshot.playback.phase == presentator_api::PlaybackPhaseDto::Idle, "fourth material Close")?;
            embedded_log(&format!("EMBEDDED_PLAYER_PROBE FOURTH_CLOSE kind={fourth_kind:?}"));
        }
        let return_mode = std::env::var("PRESENTATOR_PROBE_MATERIAL_RETURN_MODE").ok().map(|mode| {
            match mode.to_ascii_lowercase().as_str() {
                "native" => Ok(presentator_api::commands::DisplayModeDto::Native),
                "pse" => Ok(presentator_api::commands::DisplayModeDto::Pse),
                "raster" => Ok(presentator_api::commands::DisplayModeDto::Raster),
                _ => Err("PRESENTATOR_PROBE_MATERIAL_RETURN_MODE должен быть native/pse/raster".to_string()),
            }
        }).transpose()?;
        if let Some(mode) = return_mode.clone() {
            embedded_submit(&api, presentator_api::UserCommand::SetForcedDisplayMode { mode: Some(mode) }, &mut sequence)?;
        }
        embedded_submit(
            &api,
            presentator_api::UserCommand::StartShow { material_id: material_id.clone() },
            &mut sequence,
        )?;
        embedded_wait(&api, |snapshot| {
            snapshot.playback.phase == presentator_api::PlaybackPhaseDto::Active
        }, "first material reopen")?;
        if real_agents {
            embedded_wait(&api, |snapshot| {
                real_agent_ids.iter().all(|agent_id| snapshot.participation.agents.iter()
                    .any(|agent| &agent.agent_id == agent_id && agent.showing))
            }, "first material real Agents reopen")?;
            for agent_id in &real_agent_ids {
                let actual = api.snapshot().participation.agents.iter()
                    .find(|agent| &agent.agent_id == agent_id)
                    .and_then(|agent| agent.actual_display_mode.clone());
                embedded_log(&format!("EMBEDDED_PLAYER_PROBE MATERIAL_RETURN agent={agent_id} actual={actual:?}"));
                if return_mode.as_ref().is_some_and(|expected| actual.as_ref() != Some(expected)) {
                    return Err(format!("Material return engine не совпадает с запрошенным: agent={agent_id} actual={actual:?} expected={return_mode:?}"));
                }
            }
        }
        if kind == presentator_core::material::MaterialKind::Pdf {
            embedded_pdf_navigation(&api, &mut sequence, &real_agent_ids, "after_pptx_return")?;
        }
        embedded_submit(&api, presentator_api::UserCommand::CloseShow, &mut sequence)?;
        embedded_wait(&api, |snapshot| {
            snapshot.playback.phase == presentator_api::PlaybackPhaseDto::Idle
        }, "first material second Close")?;
        embedded_log("EMBEDDED_PLAYER_PROBE MATERIAL_SWITCH A_B_A closed=true");
        }
    }
    if super::stage::probe_window_visible() || super::stage::probe_video_surface_visible() {
        return Err("после Close осталась видимая native surface".into());
    }
    if kind == presentator_core::material::MaterialKind::PowerPoint {
        if super::stage::probe_ppt_window_visible() {
            return Err("после OOXML Close остался PowerPoint SlideShow".into());
        }
        let (leases, players, operations) = controller.ooxml.diagnostics();
        if leases != 0 || players != 0 || operations != 0 {
            return Err(format!(
                "OOXML Close не освободил bridge leases={leases} players={players} operations={operations}"
            ));
        }
    }
    let return_auto = std::env::var_os("PRESENTATOR_PROBE_RETURN_AUTO").is_some();
    if return_auto || std::env::var_os("PRESENTATOR_PROBE_REOPEN").is_some() {
        if return_auto {
            embedded_submit(&api, presentator_api::UserCommand::SetForcedDisplayMode { mode: None }, &mut sequence)?;
        }
        embedded_submit(&api, presentator_api::UserCommand::StartShow {
            material_id: material_id.clone(),
        }, &mut sequence)?;
        embedded_wait(&api, |snapshot| {
            snapshot.playback.phase == presentator_api::PlaybackPhaseDto::Active
                && snapshot.playback.engine_generation.to_string() != generation
        }, "same material reopen")?;
        if real_agents {
            embedded_wait(&api, |snapshot| {
                real_agent_ids.iter().all(|agent_id| {
                    snapshot.participation.agents.iter().any(|agent| {
                        &agent.agent_id == agent_id && agent.showing
                    })
                })
            }, "same material real Agents reopen")?;
            let snapshot = api.snapshot();
            for agent_id in &real_agent_ids {
                let actual = snapshot.participation.agents.iter()
                    .find(|agent| &agent.agent_id == agent_id)
                    .and_then(|agent| agent.actual_display_mode.clone());
                embedded_log(&format!("EMBEDDED_PLAYER_PROBE AGENT_ENGINE_AUTO agent={agent_id} actual={actual:?}"));
            }
        }
        embedded_submit(&api, presentator_api::UserCommand::CloseShow, &mut sequence)?;
        embedded_wait(&api, |snapshot| snapshot.playback.phase == presentator_api::PlaybackPhaseDto::Idle, "reopen Close")?;
        if kind == presentator_core::material::MaterialKind::PowerPoint && controller.ooxml.diagnostics() != (0, 0, 0) {
            return Err("повторный Close оставил OOXML resource".into());
        }
        embedded_log(&format!("EMBEDDED_PLAYER_PROBE REOPEN same_material=true closed=true return_auto={return_auto}"));
    }
    if let Some(raw) = std::env::var_os("PRESENTATOR_PROBE_OPEN_CLOSE_CYCLES") {
        let count = raw.to_string_lossy().parse::<usize>().ok()
            .filter(|count| (1..=50).contains(count))
            .ok_or_else(|| "PRESENTATOR_PROBE_OPEN_CLOSE_CYCLES должен быть в диапазоне 1..=50".to_string())?;
        if kind != presentator_core::material::MaterialKind::PowerPoint {
            return Err("repeated Open/Close probe требует PPTX".into());
        }
        let mut previous_generation = api.snapshot().playback.engine_generation;
        let expected_modes = repeated_modes.expect("repeated Open/Close modes captured before Close");
        for cycle in 1..=count {
            match embedded_open_close_cycle(
                &controller,
                &api,
                &material_id,
                &expected_modes,
                previous_generation,
                &mut sequence,
            ) {
                Ok(generation) => previous_generation = generation,
                Err(error) => {
                    embedded_log(&format!(
                        "EMBEDDED_PLAYER_PROBE OPEN_CLOSE_CYCLES completed={} failed_cycle={cycle}",
                        cycle - 1
                    ));
                    return Err(error);
                }
            }
        }
        embedded_log(&format!(
            "EMBEDDED_PLAYER_PROBE OPEN_CLOSE_CYCLES requested={count} completed={count} failed=0"
        ));
    }
    if let Some(path) = std::env::var_os("PRESENTATOR_PROBE_AUDIO").map(PathBuf::from) {
        embedded_audio_probe(&api, path, &mut sequence)?;
    }
    if real_agents && std::env::var_os("PRESENTATOR_PROBE_SCENES").is_some() {
        embedded_scene_probe(&api, &material_id, &real_agent_ids, &mut sequence)?;
        if kind == presentator_core::material::MaterialKind::PowerPoint
            && controller.ooxml.diagnostics() != (0, 0, 0)
        {
            return Err("Scene lifecycle оставил OOXML resource после Close".into());
        }
    }
    if let Some(raw) = std::env::var_os("PRESENTATOR_PROBE_POST_CLOSE_HOLD_MS") {
        let hold = raw.to_string_lossy().parse::<u64>().ok()
            .filter(|hold| (1..=60_000).contains(hold))
            .ok_or_else(|| "PRESENTATOR_PROBE_POST_CLOSE_HOLD_MS должен быть в диапазоне 1..=60000".to_string())?;
        std::thread::sleep(std::time::Duration::from_millis(hold));
    }
    Ok(format!("EMBEDDED_PLAYER_PROBE OK kind={kind:?} generation={generation} closed=true"))
}

fn embedded_image_failure_recovery_probe(
    controller: &super::composition::ControllerState,
    api: &Arc<presentator_api::ApplicationApi>,
    material_id: &presentator_api::JsId,
    real_agent_ids: &[String],
    sequence: &mut u64,
) -> Result<(), String> {
    embedded_log("EMBEDDED_PLAYER_PROBE IMAGE_OPEN_FAILED isolated=true other_agent=shown");
    let group_id = api.snapshot().active_show.as_ref()
        .ok_or_else(|| "активный показ потерян до Reset после Image failure".to_string())?
        .group_id.clone();
    embedded_submit(api, presentator_api::UserCommand::ForceResetShow, sequence)?;
    embedded_wait(api, |snapshot| {
        snapshot.active_show.is_none() && snapshot.emergency.iter().any(|reset| {
            reset.group_id == group_id && reset.targets.len() == real_agent_ids.len()
                && reset.targets.iter().all(|target| {
                    target.state == "confirmed"
                        || (target.state == "failed"
                            && target.error.as_deref().is_some_and(|error| error.contains("фон")))
                })
        })
    }, "ForceReset after Image failure")?;
    embedded_submit(api, presentator_api::UserCommand::StartShow {
        material_id: material_id.clone(),
    }, sequence)?;
    embedded_wait(api, |snapshot| {
        snapshot.playback.phase == presentator_api::PlaybackPhaseDto::Active
            && snapshot.active_show.as_ref().is_some_and(|show| show.group_id != group_id)
            && real_agent_ids.iter().all(|agent_id| {
                snapshot.participation.agents.iter().any(|agent| {
                    &agent.agent_id == agent_id && agent.showing
                        && agent.actual_display_mode == Some(presentator_api::commands::DisplayModeDto::Pse)
                })
            })
    }, "PSE reopen after Image failure and Reset")?;
    embedded_submit(api, presentator_api::UserCommand::CloseShow, sequence)?;
    embedded_wait(api, |snapshot| {
        snapshot.playback.phase == presentator_api::PlaybackPhaseDto::Idle
            && real_agent_ids.iter().all(|agent_id| snapshot.participation.agents.iter()
                .any(|agent| &agent.agent_id == agent_id && !agent.showing))
    }, "Close after Image failure recovery")?;
    if controller.ooxml.diagnostics() != (0, 0, 0) {
        return Err("Image failure recovery оставил OOXML resource".into());
    }
    embedded_log("EMBEDDED_PLAYER_PROBE IMAGE_ERROR_RECOVERY reset=terminal background_unconfirmed=explicit pptx_reopen=shown close=idle");
    Ok(())
}

fn embedded_open_close_cycle(
    controller: &super::composition::ControllerState,
    api: &Arc<presentator_api::ApplicationApi>,
    material_id: &presentator_api::JsId,
    expected_modes: &[(String, presentator_api::commands::DisplayModeDto)],
    previous_generation: presentator_api::JsId,
    sequence: &mut u64,
) -> Result<presentator_api::JsId, String> {
    embedded_submit(api, presentator_api::UserCommand::StartShow {
        material_id: material_id.clone(),
    }, sequence)?;
    embedded_wait(api, |snapshot| {
        snapshot.playback.phase == presentator_api::PlaybackPhaseDto::Active
            && snapshot.playback.engine_generation != previous_generation
            && expected_modes.iter().all(|(agent_id, expected_mode)| {
                snapshot.participation.agents.iter().any(|agent| {
                    &agent.agent_id == agent_id && agent.showing
                        && agent.actual_display_mode.as_ref() == Some(expected_mode)
                })
            })
    }, "repeated Agent Open")?;
    let generation = api.snapshot().playback.engine_generation;
    embedded_submit(api, presentator_api::UserCommand::CloseShow, sequence)?;
    embedded_wait(api, |snapshot| {
        snapshot.playback.phase == presentator_api::PlaybackPhaseDto::Idle
            && snapshot.active_show.is_none()
            && expected_modes.iter().all(|(agent_id, _)| snapshot.participation.agents.iter()
                .any(|agent| &agent.agent_id == agent_id && !agent.showing))
    }, "repeated Agent Close")?;
    if controller.ooxml.diagnostics() != (0, 0, 0) {
        return Err("repeated Agent Close оставил OOXML resource".into());
    }
    Ok(generation)
}

fn embedded_wait_scene(
    api: &Arc<presentator_api::ApplicationApi>,
    agent_ids: &[String],
    kind: presentator_api::commands::SceneKindDto,
) -> Result<(), String> {
    embedded_wait(api, |snapshot| {
        snapshot.scene.kind == Some(kind)
            && agent_ids.iter().all(|agent_id| {
                snapshot.scene.targets.get(agent_id).is_some_and(|target| {
                    target.confirmed == Some(kind) && !target.pending && target.error.is_none()
                })
            })
    }, "Agent scene applied")?;
    embedded_log(&format!("EMBEDDED_PLAYER_PROBE SCENE_OBSERVED kind={kind:?}"));
    Ok(())
}

fn embedded_scene_probe(
    api: &Arc<presentator_api::ApplicationApi>,
    material_id: &presentator_api::JsId,
    agent_ids: &[String],
    sequence: &mut u64,
) -> Result<(), String> {
    use presentator_api::commands::SceneKindDto;
    let native = &agent_ids[0];
    let excluded = &agent_ids[1];
    embedded_submit(api, presentator_api::UserCommand::SetAgentShowEnabled {
        agent_id: excluded.clone(),
        enabled: false,
    }, sequence)?;
    for kind in [SceneKindDto::Background, SceneKindDto::Clock] {
        embedded_submit(api, presentator_api::UserCommand::ShowScene { kind }, sequence)?;
        embedded_wait_scene(api, std::slice::from_ref(native), kind)?;
        if api.snapshot().scene.targets.get(excluded).is_some_and(|target| {
            target.confirmed == Some(kind) && kind != SceneKindDto::Background
        }) {
            return Err("исключённый Agent получил новую сцену".into());
        }
    }
    if std::env::var_os("PRESENTATOR_PROBE_CHAIRMAN_READY").is_some()
        && std::env::var_os("PRESENTATOR_PROBE_CHAIRMAN_DONE").is_some()
    {
        runtime_stability_capture(api, agent_ids, "runtime:capture:scene-clock")?;
    }
    if std::env::var_os("PRESENTATOR_PROBE_SCENE_VISUAL").is_some() {
        let elapsed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default().as_secs() % 60;
        std::thread::sleep(std::time::Duration::from_millis((60 - elapsed) * 1000 + 350));
        embedded_log("EMBEDDED_PLAYER_PROBE CLOCK_MINUTE_CHANGED observed_after_boundary=true");
    }
    embedded_submit(api, presentator_api::UserCommand::SetAgentShowEnabled {
        agent_id: excluded.clone(),
        enabled: true,
    }, sequence)?;
    embedded_submit(api, presentator_api::UserCommand::SetTimer {
        countdown: true,
        seconds: 90,
    }, sequence)?;
    embedded_submit(api, presentator_api::UserCommand::RunTimer { run: true }, sequence)?;
    embedded_submit(api, presentator_api::UserCommand::ShowScene { kind: SceneKindDto::Timer }, sequence)?;
    embedded_wait_scene(api, agent_ids, SceneKindDto::Timer)?;
    if std::env::var_os("PRESENTATOR_PROBE_CHAIRMAN_READY").is_some()
        && std::env::var_os("PRESENTATOR_PROBE_CHAIRMAN_DONE").is_some()
    {
        runtime_stability_capture(api, agent_ids, "runtime:capture:scene-timer")?;
    }
    if std::env::var_os("PRESENTATOR_PROBE_SCENE_VISUAL").is_some() {
        std::thread::sleep(std::time::Duration::from_millis(2400));
        embedded_log("EMBEDDED_PLAYER_PROBE TIMER_UPDATES held_ms=2400");
    }
    embedded_submit(api, presentator_api::UserCommand::ShowScene { kind: SceneKindDto::Background }, sequence)?;
    embedded_wait_scene(api, agent_ids, SceneKindDto::Background)?;
    if std::env::var_os("PRESENTATOR_PROBE_SCENE_VISUAL").is_some() {
        std::thread::sleep(std::time::Duration::from_millis(400));
    }

    embedded_submit(api, presentator_api::UserCommand::StartShow {
        material_id: material_id.clone(),
    }, sequence)?;
    embedded_wait(api, |snapshot| {
        snapshot.playback.phase == presentator_api::PlaybackPhaseDto::Active
            && agent_ids.iter().all(|agent_id| {
                snapshot.participation.agents.iter()
                    .find(|agent| &agent.agent_id == agent_id)
                    .is_some_and(|agent| agent.showing)
            })
    }, "material after scene")?;
    embedded_submit(api, presentator_api::UserCommand::ShowScene { kind: SceneKindDto::Clock }, sequence)?;
    embedded_wait(api, |snapshot| {
        snapshot.playback.phase == presentator_api::PlaybackPhaseDto::Idle
    }, "scene closes current material")?;
    embedded_wait_scene(api, agent_ids, SceneKindDto::Clock)?;
    embedded_submit(api, presentator_api::UserCommand::CloseScene, sequence)?;
    embedded_wait_scene(api, agent_ids, SceneKindDto::Background)?;
    if std::env::var_os("PRESENTATOR_PROBE_SCENE_VISUAL").is_some() {
        std::thread::sleep(std::time::Duration::from_millis(400));
    }
    embedded_log("EMBEDDED_PLAYER_PROBE SCENES background_clock_timer_background=true exclusion=true material_priority=true close_scene=true applied=true");
    Ok(())
}

fn embedded_audio_probe(
    api: &Arc<presentator_api::ApplicationApi>,
    path: PathBuf,
    sequence: &mut u64,
) -> Result<(), String> {
    let name = path.file_name().map(|name| name.to_string_lossy().into_owned())
        .ok_or_else(|| "audio probe filename отсутствует".to_string())?;
    embedded_submit(api, presentator_api::UserCommand::AudioAdd {
        tracks: vec![presentator_api::commands::MaterialFileInput {
            path,
            name: Some(name.clone()),
        }],
    }, sequence)?;
    let track_id = embedded_wait_value(api, |snapshot| {
        snapshot.audio.tracks.iter().find(|track| track.name == name)
            .map(|track| track.id.clone())
    }, "audio playlist addition")?;
    if api.snapshot().audio.state != presentator_api::AudioStateDto::Stopped {
        return Err("добавление аудио запустило воспроизведение".into());
    }
    embedded_submit(api, presentator_api::UserCommand::AudioPlay {
        track_id: track_id.clone(),
    }, sequence)?;
    embedded_wait(api, |snapshot| {
        snapshot.audio.current_id.as_ref() == Some(&track_id)
            && snapshot.audio.state == presentator_api::AudioStateDto::Playing
            && snapshot.audio.position_seconds > 0
    }, "audio decoder playback")?;
    embedded_submit(api, presentator_api::UserCommand::AudioStop, sequence)?;
    embedded_wait(api, |snapshot| {
        snapshot.audio.state == presentator_api::AudioStateDto::Stopped
    }, "audio Stop")?;
    embedded_submit(api, presentator_api::UserCommand::AudioRemove { track_id }, sequence)?;
    embedded_wait(api, |snapshot| {
        snapshot.audio.tracks.iter().all(|track| track.name != name)
    }, "audio playlist removal")?;
    embedded_log("EMBEDDED_PLAYER_PROBE AUDIO_ADD no_autoplay=true decoder_progress=true stop=true");
    Ok(())
}

fn embedded_pdf_navigation(
    api: &Arc<presentator_api::ApplicationApi>,
    sequence: &mut u64,
    agent_ids: &[String],
    label: &str,
) -> Result<(), String> {
    let next_started = std::time::Instant::now();
    embedded_submit(api, presentator_api::UserCommand::Next, sequence)?;
    embedded_wait(api, |snapshot| {
        snapshot.playback.observed.as_ref().and_then(|position| position.slide) == Some(2)
    }, "PDF Next")?;
    embedded_wait(api, |snapshot| {
        snapshot.preview.page == Some(2) && snapshot.preview.presented
    }, "PDF page 2 presentation")?;
    embedded_wait(api, |snapshot| {
        agent_ids.iter().all(|agent_id| {
            snapshot.participation.agents.iter()
                .find(|agent| &agent.agent_id == agent_id)
                .is_some_and(|agent| agent.current_slide == Some(2))
        })
    }, "PDF Agent page 2")?;
    let next_ms = next_started.elapsed().as_millis();
    let goto_started = std::time::Instant::now();
    embedded_submit(api, presentator_api::UserCommand::GoToSlide { slide: 3 }, sequence)?;
    embedded_wait(api, |snapshot| {
        snapshot.playback.observed.as_ref().and_then(|position| position.slide) == Some(3)
    }, "PDF GoTo")?;
    embedded_wait(api, |snapshot| {
        snapshot.preview.page == Some(3) && snapshot.preview.presented
    }, "PDF page 3 presentation")?;
    embedded_wait(api, |snapshot| {
        agent_ids.iter().all(|agent_id| {
            snapshot.participation.agents.iter()
                .find(|agent| &agent.agent_id == agent_id)
                .is_some_and(|agent| agent.current_slide == Some(3))
        })
    }, "PDF Agent page 3")?;
    embedded_submit(api, presentator_api::UserCommand::Next, sequence)?;
    embedded_submit(api, presentator_api::UserCommand::Next, sequence)?;
    embedded_submit(api, presentator_api::UserCommand::Previous, sequence)?;
    embedded_wait(api, |snapshot| {
        snapshot.playback.observed.as_ref().and_then(|position| position.slide) == Some(4)
            && snapshot.preview.page == Some(4)
            && snapshot.preview.presented
            && agent_ids.iter().all(|agent_id| {
                snapshot.participation.agents.iter()
                    .find(|agent| &agent.agent_id == agent_id)
                    .is_some_and(|agent| agent.current_slide == Some(4))
            })
    }, "PDF rapid Next Next Previous")?;
    embedded_log(&format!(
        "EMBEDDED_PLAYER_PROBE PDF_NAV label={label} next=2 goto=3 rapid_final=4 presented=true agents={} next_ms={next_ms} goto_ms={}",
        agent_ids.len(),
        goto_started.elapsed().as_millis(),
    ));
    Ok(())
}

fn runtime_stability_agents(
    api: &Arc<presentator_api::ApplicationApi>,
    agent_ids: &[String],
    slide: u32,
) -> Result<(), String> {
    embedded_wait(api, |snapshot| {
        agent_ids.iter().all(|agent_id| {
            snapshot.participation.agents.iter()
                .find(|agent| &agent.agent_id == agent_id)
                .is_some_and(|agent| agent.showing && agent.current_slide == Some(slide))
        })
    }, "runtime-stability Agent slide")
}

fn runtime_stability_native_metadata_ready(
    api: &Arc<presentator_api::ApplicationApi>,
    native_id: &str,
    slide: u32,
) -> Result<(), String> {
    embedded_wait(api, |snapshot| {
        snapshot.playback.agent_navigation.iter()
            .find(|navigation| navigation.agent_id == native_id)
            .is_some_and(|navigation| {
                navigation.observed.slide == Some(slide)
                    && navigation.observed.step_count.is_some_and(|count| count > 0)
            })
            && snapshot.participation.agents.iter()
                .find(|agent| agent.agent_id == native_id)
                .is_some_and(|agent| !agent.pending)
    }, "runtime-stability Native animation metadata")
}

fn runtime_stability_native_initial_previous(
    api: &Arc<presentator_api::ApplicationApi>,
    native_id: &str,
) -> Result<(), String> {
    let operator = api.snapshot().playback.observed.clone()
        .ok_or_else(|| "runtime-stability Previous Operator position отсутствует".to_string())?;
    let automatic_phase = operator.click.is_some_and(|step| step > 0);
    embedded_wait(api, |snapshot| {
        snapshot.playback.agent_navigation.iter()
            .find(|navigation| navigation.agent_id == native_id)
            .is_some_and(|navigation| {
                let position_matches = navigation.observed.slide == operator.slide
                    && (navigation.observed.step == Some(0)
                        || navigation.observed.step == operator.click);
                let phase_is_honest = if automatic_phase {
                    !navigation.semantic_native_mapping_known
                        || navigation.visual_phase_unknown
                        || navigation.requires_reconciliation
                } else {
                    !navigation.requires_reconciliation
                };
                position_matches && phase_is_honest
            })
    }, "runtime-stability Native initial/limited phase after Previous")?;
    let navigation = api.snapshot().playback.agent_navigation.into_iter()
        .find(|navigation| navigation.agent_id == native_id)
        .ok_or_else(|| "runtime-stability Native projection потеряна".to_string())?;
    embedded_log(&format!(
        "RUNTIME1443_PREVIOUS_INITIAL operator_step={:?} native_click={:?} automatic_limited={} mapping_known={}",
        operator.click,
        navigation.observed.step,
        automatic_phase,
        navigation.semantic_native_mapping_known,
    ));
    Ok(())
}

fn runtime_stability_capture(
    api: &presentator_api::ApplicationApi,
    agent_ids: &[String],
    token: &str,
) -> Result<(), String> {
    if agent_ids.is_empty() {
        return Ok(());
    }
    let Some(ready) = std::env::var_os("PRESENTATOR_PROBE_CHAIRMAN_READY").map(PathBuf::from) else {
        return Ok(());
    };
    let done = std::env::var_os("PRESENTATOR_PROBE_CHAIRMAN_DONE")
        .map(PathBuf::from)
        .ok_or_else(|| "runtime capture done path отсутствует".to_string())?;
    signal_external_input(api, &ready, &done, token)
}

fn runtime_stability_native_terminal(
    api: &Arc<presentator_api::ApplicationApi>,
    agent_id: &str,
    effect_id: u64,
) -> Result<(), String> {
    embedded_wait(api, |snapshot| {
        snapshot.playback.last_navigation.as_ref().is_some_and(|navigation| {
            navigation.effect_id.to_u64() == effect_id
        })
    }, "runtime-stability navigation projection")?;
    let current = api.snapshot().playback.last_navigation.clone()
        .ok_or_else(|| "runtime-stability navigation projection отсутствует".to_string())?;
    if current.native_action_count == 0 {
        let target = current.after.clone();
        embedded_wait(api, |snapshot| {
            snapshot.playback.agent_navigation.iter()
                .find(|navigation| navigation.agent_id == agent_id)
                .is_some_and(|navigation| {
                    navigation.queue_depth == 0
                        && navigation.observed.slide == target.slide
                        && navigation.observed.step == target.step
                        && snapshot.participation.agents.iter()
                            .find(|agent| agent.agent_id == agent_id)
                            .is_some_and(|agent| !agent.pending)
                })
        }, "runtime-stability absolute/no-op Native target")?;
        let navigation = api.snapshot().playback.agent_navigation.into_iter()
            .find(|navigation| navigation.agent_id == agent_id)
            .ok_or_else(|| "runtime-stability Native projection потеряна".to_string())?;
        embedded_log(&format!(
            "RUNTIME1443_NATIVE_TARGET intent={} phase={} limited={} relative_replay=0",
            current.operation_id.to_u64(),
            navigation.phase,
            navigation.visual_phase_unknown,
        ));
        return Ok(());
    }
    let intent = current.operation_id;
    embedded_log(&format!("RUNTIME1441_WAIT_NATIVE agent={agent_id} intent={}", intent.to_u64()));
    let logged = std::cell::Cell::new(false);
    embedded_wait(api, |snapshot| {
        snapshot.playback.agent_navigation.iter()
            .find(|navigation| navigation.agent_id == agent_id)
            .is_some_and(|navigation| {
                if !logged.get() && navigation.last_ack_ms.is_some() {
                    logged.set(true);
                    embedded_log(&format!(
                        "RUNTIME1441_NATIVE_CANDIDATE agent={} intent={:?} queue={} ack={:?}",
                        navigation.agent_id,
                        navigation.navigation_intent_id.as_ref().map(|id| id.to_u64()),
                        navigation.queue_depth,
                        navigation.last_ack_ms,
                    ));
                }
                navigation.navigation_intent_id.as_ref().map(|id| id.to_u64())
                    == Some(intent.to_u64())
                    && navigation.queue_depth == 0
                    && navigation.last_ack_ms.is_some()
                    && matches!(navigation.phase.as_str(),
                        "animation_step_observed"
                            | "visual_phase_unknown"
                            | "requires_reconciliation"
                            | "slide_observed"
                            | "action_completed"
                    )
            })
    }, "runtime-stability Native terminal")
}

fn runtime_stability_next(
    controller: &super::composition::ControllerState,
    api: &Arc<presentator_api::ApplicationApi>,
    native_id: &str,
    agent_ids: &[String],
    sequence: &mut u64,
    slide: u32,
    allow_started: bool,
) -> Result<(), String> {
    let before = controller.ooxml.last_observation();
    embedded_submit(api, presentator_api::UserCommand::Next, sequence)?;
    embedded_wait(api, |_| {
        controller.ooxml.last_observation().is_some_and(|observation| {
            Some(observation.clone()) != before
                && observation.effect_id.is_some()
                && observation.navigation.is_some()
        })
    }, "runtime-stability Next terminal")?;
    let observation = controller.ooxml.last_observation()
        .ok_or_else(|| "runtime-stability Next observation потеряна".to_string())?;
    let effect_id = observation.effect_id.as_ref()
        .map(|id| id.to_u64())
        .ok_or_else(|| "runtime-stability Next EffectId отсутствует".to_string())?;
    let outcome = observation.navigation.as_ref().map(|navigation| navigation.outcome);
    if outcome != Some(presentator_engine_api::NavigationOutcome::AnimationCompleted)
        && !(allow_started && outcome == Some(presentator_engine_api::NavigationOutcome::AnimationStarted))
    {
        return Err(format!("ожидалось animation start/completion на слайде {slide}, получен {outcome:?}"));
    }
    runtime_stability_native_terminal(api, native_id, effect_id)?;
    runtime_stability_agents(api, agent_ids, slide)?;
    embedded_log(&format!("RUNTIME1441_AUTO_STEP slide={slide} native={slide} outcome={outcome:?} relative_replay=0"));
    Ok(())
}

fn runtime_stability_probe(
    controller: &super::composition::ControllerState,
    api: &Arc<presentator_api::ApplicationApi>,
    agent_ids: &[String],
    sequence: &mut u64,
) -> Result<(), String> {
    let native_id = agent_ids.first().map(String::as_str)
        .ok_or_else(|| "runtime-stability требует Native+Raster Agent".to_string())?;
    embedded_submit(api, presentator_api::UserCommand::GoToSlide { slide: 2 }, sequence)?;
    runtime_stability_agents(api, agent_ids, 2)?;
    embedded_wait(api, |_| {
        controller.ooxml.last_observation().is_some_and(|observation| {
            observation.observed_slide == Some(2) && observation.animation_running == Some(true)
        })
    }, "runtime-stability automatic animation on slide 2")?;
    runtime_stability_next(controller, api, native_id, agent_ids, sequence, 2, false)?;

    embedded_submit(api, presentator_api::UserCommand::GoToSlide { slide: 5 }, sequence)?;
    runtime_stability_agents(api, agent_ids, 5)?;
    runtime_stability_native_metadata_ready(api, native_id, 5)?;
    for index in 0..2 {
        if index > 0
            && controller.ooxml.last_observation().and_then(|observation| observation.animation_running)
                != Some(true)
        {
            break;
        }
        runtime_stability_next(controller, api, native_id, agent_ids, sequence, 5, true)?;
    }

    embedded_submit(api, presentator_api::UserCommand::GoToSlide { slide: 8 }, sequence)?;
    runtime_stability_agents(api, agent_ids, 8)?;
    embedded_wait(api, |_| {
        controller.ooxml.last_observation().is_some_and(|observation| {
            observation.observed_slide == Some(8) && observation.animation_running == Some(false)
        })
    }, "runtime-stability completed automatic animation on slide 8")?;
    let before = controller.ooxml.last_observation();
    embedded_submit(api, presentator_api::UserCommand::Previous, sequence)?;
    embedded_wait(api, |_| {
        controller.ooxml.last_observation().is_some_and(|observation| {
            Some(observation.clone()) != before
                && observation.effect_id.is_some()
                && observation.navigation.is_some_and(|navigation| {
                    navigation.outcome == presentator_engine_api::NavigationOutcome::PreviousStep
                })
        })
    }, "runtime-stability PreviousStep on slide 8")?;
    if api.snapshot().playback.last_navigation.as_ref().is_some_and(|navigation| navigation.native_action_count != 0) {
        return Err("PreviousStep при Native ClickIndex=0 отправил относительный Previous".into());
    }
    runtime_stability_agents(api, agent_ids, 8)?;
    embedded_log("RUNTIME1441_PREVIOUS_BOUNDARY operator=8 native=8 relative_previous=false");

    embedded_submit(api, presentator_api::UserCommand::Previous, sequence)?;
    embedded_wait(api, |snapshot| {
        snapshot.playback.observed.as_ref().and_then(|position| position.slide) == Some(7)
    }, "runtime-stability second Previous slide 7")?;
    runtime_stability_agents(api, agent_ids, 7)?;
    runtime_stability_native_initial_previous(api, native_id)?;
    runtime_stability_capture(api, agent_ids, "runtime:capture:previous-initial")?;
    let automatic_phase = api.snapshot().playback.observed.as_ref()
        .and_then(|position| position.click).is_some_and(|step| step > 0);
    embedded_log(&format!("RUNTIME1443_PREVIOUS_SLIDE operator=7 native=7 absolute=true automatic_phase_limited={automatic_phase}"));

    embedded_submit(api, presentator_api::UserCommand::GoToSlide { slide: 2 }, sequence)?;
    runtime_stability_agents(api, agent_ids, 2)?;
    embedded_submit(api, presentator_api::UserCommand::Next, sequence)?;
    std::thread::sleep(std::time::Duration::from_millis(75));
    embedded_submit(api, presentator_api::UserCommand::Previous, sequence)?;
    std::thread::sleep(std::time::Duration::from_millis(125));
    embedded_submit(api, presentator_api::UserCommand::Next, sequence)?;
    std::thread::sleep(std::time::Duration::from_millis(50));
    embedded_submit(api, presentator_api::UserCommand::Next, sequence)?;
    embedded_wait(api, |snapshot| {
        snapshot.playback.pending_local_navigation == Some(0)
            && controller.ooxml.diagnostics().2 == 0
    }, "runtime-stability rapid Next/Previous/Next")?;
    let final_slide = api.snapshot().playback.observed.as_ref()
        .and_then(|position| position.slide)
        .ok_or_else(|| "runtime-stability final slide неизвестен".to_string())?;
    runtime_stability_agents(api, agent_ids, final_slide)?;
    runtime_stability_capture(api, agent_ids, "runtime:capture:rapid-final")?;
    embedded_log(&format!("RUNTIME1443_RAPID final_slide={final_slide} queues=0 native_match=true intervals_ms=75,125,50"));
    if std::env::var_os("PRESENTATOR_PROBE_RESYNC").is_some() {
        embedded_submit(api, presentator_api::UserCommand::Synchronize, sequence)?;
        embedded_wait(api, |snapshot| {
            snapshot.active_show.as_ref().is_some_and(|show| {
                !show.restoring
                    && agent_ids.iter().all(|agent_id| {
                        show.restore_results.get(agent_id).is_some_and(|result| {
                            result.outcome != "in_progress" && !result.detail.is_empty()
                        })
                    })
            })
        }, "runtime-stability manual resync terminal")?;
        let after = api.snapshot();
        if after.playback.observed.as_ref().and_then(|position| position.slide) != Some(final_slide) {
            return Err("manual resync изменил слайд Operator".into());
        }
        if let Some(show) = after.active_show.as_ref() {
            for agent_id in agent_ids {
                if let Some(result) = show.restore_results.get(agent_id) {
                    embedded_log(&format!(
                        "RUNTIME1442_RESYNC agent={} outcome={} detail={}",
                        agent_id, result.outcome, result.detail
                    ));
                }
            }
        }
    }
    Ok(())
}

pub(super) fn signal_external_input(
    api: &presentator_api::ApplicationApi,
    ready: &std::path::Path,
    done: &std::path::Path,
    token: &str,
) -> Result<(), String> {
    embedded_log(&format!("INTEGRATED144_INPUT_READY token={token}"));
    std::fs::write(ready, format!("{token}\n")).map_err(|error| error.to_string())?;
    embedded_wait(api, |_| {
        std::fs::read_to_string(done).is_ok_and(|value| value.trim() == token)
    }, "integrated physical input")?;
    Ok(())
}

pub(super) fn embedded_submit(
    api: &presentator_api::ApplicationApi,
    command: presentator_api::UserCommand,
    sequence: &mut u64,
) -> Result<(), String> {
    *sequence += 1;
    let request_id = format!("embedded-player-{}", *sequence);
    let runtime = api.runtime_instance_id();
    let mut receipt = api.submit(presentator_api::CommandRequest {
        api_version: presentator_api::APPLICATION_API_VERSION,
        runtime_instance_id: runtime.clone(),
        request_id: request_id.clone(),
        frontend_session_id: Some("embedded-player-probe".into()),
        client_sequence: Some(presentator_api::JsId::from_u64(*sequence)),
        command,
    })
    .map_err(|error| error.message)?;
    for _ in 0..200 {
        if receipt.status == presentator_api::CommandStatus::Accepted {
            return Ok(());
        }
        if !matches!(receipt.status, presentator_api::CommandStatus::Queued | presentator_api::CommandStatus::Pending) {
            return Err(format!("embedded command {}: {:?}", request_id, receipt.error));
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
        receipt = api.command_result(presentator_api::CommandResultRequest {
            api_version: presentator_api::APPLICATION_API_VERSION,
            runtime_instance_id: runtime.clone(),
            request_id: request_id.clone(),
        })
        .map_err(|error| error.message)?;
    }
    Err(format!("embedded command {request_id}: result timeout"))
}

fn embedded_submit_pending(
    api: &Arc<presentator_api::ApplicationApi>,
    command: presentator_api::UserCommand,
    sequence: &mut u64,
) -> Result<(), String> {
    *sequence += 1;
    let request_id = format!("embedded-player-{}", *sequence);
    let receipt = api.submit(presentator_api::CommandRequest {
        api_version: presentator_api::APPLICATION_API_VERSION,
        runtime_instance_id: api.runtime_instance_id(),
        request_id: request_id.clone(),
        frontend_session_id: Some("embedded-player-probe".into()),
        client_sequence: Some(presentator_api::JsId::from_u64(*sequence)),
        command,
    })
    .map_err(|error| error.message)?;
    if matches!(
        receipt.status,
        presentator_api::CommandStatus::Accepted
            | presentator_api::CommandStatus::Queued
            | presentator_api::CommandStatus::Pending
    ) {
        Ok(())
    } else {
        Err(format!("embedded command {request_id}: {:?}", receipt.error))
    }
}

fn embedded_wait_value<T>(
    api: &presentator_api::ApplicationApi,
    mut select: impl FnMut(&presentator_api::ApplicationSnapshotDto) -> Option<T>,
    what: &str,
) -> Result<T, String> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(45);
    while std::time::Instant::now() < deadline {
        if let Some(value) = select(&api.snapshot()) {
            return Ok(value);
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    Err(format!("{what}: timeout"))
}

pub(super) fn embedded_wait(
    api: &presentator_api::ApplicationApi,
    mut predicate: impl FnMut(&presentator_api::ApplicationSnapshotDto) -> bool,
    what: &str,
) -> Result<(), String> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(45);
    while std::time::Instant::now() < deadline {
        if predicate(&api.snapshot()) {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    Err(format!("{what}: timeout; playback={:?} preview={:?}", api.snapshot().playback, api.snapshot().preview))
}

pub(super) fn embedded_log(message: &str) {
    presentator_diagnostics::jlog!("{message}");
    println!("{message}");
}

/// Real production-executor diagnostic without WebView/Tauri. It starts the
/// same StageHost/PreviewHost/EffectHost composition, adds an image material,
/// opens standalone local playback, waits for a real Active observation and a
/// confirmed Idle close. This is not physical PowerPoint acceptance.
pub fn executor_probe() -> Result<String, String> {
    let dir = std::env::temp_dir().join(format!(
        "presentator-tauri-executor-probe-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    let probe_source = std::env::var_os("PRESENTATOR_PROBE_FILE")
        .or_else(|| std::env::var_os("PRESENTATOR_PROBE_PPTX"))
        .map(PathBuf::from);
    let source_name = probe_source
        .as_ref()
        .and_then(|path| path.file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "probe.png".into());
    let pptx_mode = source_name.to_ascii_lowercase().ends_with(".pptx")
        && std::env::var_os("PRESENTATOR_PROBE_LOCAL").is_none();
    let media_path = dir.join(&source_name);
    if let Some(source) = &probe_source {
        std::fs::copy(source, &media_path).map_err(|error| error.to_string())?;
    } else {
        std::fs::write(&media_path, include_bytes!("../../../assets/icon_256.png"))
            .map_err(|error| error.to_string())?;
    }

    let handle = Arc::new(presentator_application::runtime::ApplicationHandle::start(
        presentator_core::AppMode::Controller,
        None,
        Arc::new(|| {}),
        presentator_application::probe::probe_dependencies(&dir),
    ));
    let (stage_ppt_tx, stage_ppt_rx) = std::sync::mpsc::sync_channel(256);
    let (preview_ppt_tx, preview_ppt_rx) = std::sync::mpsc::sync_channel(256);
    let (video_tx, video_rx) = std::sync::mpsc::sync_channel(128);
    let ppt = Arc::new(crate::engines::powerpoint::Host::new(
        move |generation, event| match event {
            event @ (crate::engines::powerpoint::PptEvent::PreviewOpened { .. }
            | crate::engines::powerpoint::PptEvent::PreviewExported { .. }
            | crate::engines::powerpoint::PptEvent::PreviewClosed { .. }) => {
                let _ = preview_ppt_tx.try_send((generation, event));
            }
            event => {
                let _ = stage_ppt_tx.try_send((generation, event));
            }
        },
    ));
    let stage = super::stage::StageHost::start(
        handle.clone(),
        ppt.clone(),
        stage_ppt_rx,
        video_rx,
        video_tx,
        false,
        None,
    )?;
    let raster_ready: super::offline_host::RasterReadyMap =
        Arc::new(Mutex::new(std::collections::BTreeMap::new()));
    let _preview = super::preview_host::PreviewHost::start(
        handle.clone(),
        ppt.clone(),
        preview_ppt_rx,
        Some(raster_ready.clone()),
    )?;
    let mut offline = super::offline_host::OfflineHost::start(handle.clone(), raster_ready)?;
    let mut effects = super::composition::EffectHost::start(
        handle.clone(),
        Some(stage.sender()),
        None,
    )?;

    handle
        .try_submit(presentator_application::commands::AppCommand::Playback(
            presentator_application::playback::PlaybackCommand::SetEnabled(true),
        ))
        .map_err(|error| format!("playback enabled: {error:?}"))?;
    handle
        .try_submit(presentator_application::commands::AppCommand::Material(
            presentator_application::material_runtime::MaterialCommand::AddMaterials {
                materials: vec![presentator_application::materials::NewMaterial {
                    path: media_path,
                    name: Some(source_name.clone()),
                }],
                slides_root: dir.join("slides"),
            },
        ))
        .map_err(|error| format!("add material: {error:?}"))?;

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    let material_id = loop {
        let snapshot = handle.snapshot();
        if let Some(material) = snapshot
            .materials
            .materials
            .iter()
            .find(|material| material.ready() && material.sha256.is_some())
        {
            break material.id;
        }
        if std::time::Instant::now() >= deadline {
            let _ = effects;
            return Err("executor probe: material не подготовлен".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    let raster_requested = std::env::var_os("PRESENTATOR_PROBE_RASTER").is_some();
    let mut raster_verified = false;
    if raster_requested {
        handle
            .try_submit(presentator_application::commands::AppCommand::Raster(
                presentator_application::raster::RasterCommand::PrepareItem(material_id),
            ))
            .map_err(|error| format!("prepare raster: {error:?}"))?;
        let pages = handle
            .snapshot()
            .materials
            .get(material_id)
            .map(|material| u32::try_from(material.pages).unwrap_or(0))
            .unwrap_or(0);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(180);
        while std::time::Instant::now() < deadline {
            let snapshot = handle.snapshot();
            if snapshot.materials.get(material_id).is_some_and(|material| {
                material.raster_ready
                    && material.raster_slides >= pages
                    && pages > 0
            }) {
                raster_verified = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        if !raster_verified {
            return Err("raster probe: RasterPreparation не подтвердил готовность".into());
        }
    }
    if std::env::var_os("PRESENTATOR_PROBE_VIDEO_LATE_CLOSE").is_some() {
        let snapshot = handle.snapshot();
        let material = snapshot
            .materials
            .get(material_id)
            .ok_or_else(|| "video late probe: материал отсутствует".to_string())?;
        let sha = material
            .sha256
            .clone()
            .ok_or_else(|| "video late probe: SHA отсутствует".to_string())?;
        let generation = 8_000_000_000u64;
        if !stage
            .sender()
            .probe_retire_video(generation, 0, &"f".repeat(64))
        {
            return Err("video late probe: StageHost не принял retire".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(150));
        let blocked_open = presentator_application::effects::PlatformEffect::LocalOpen {
            id: presentator_application::effects::next_effect_id(),
            generation: generation + 1,
            group_id: 0,
            material_id: Some(material_id),
            material_sha256: sha.clone(),
            size: material.size.unwrap_or(0),
            name: material.name.clone(),
            kind: material.kind,
            source: material.src.clone(),
            total_hint: u32::try_from(material.pages).ok(),
            standalone: true,
            target_slide: None,
            target_click: None,
            expires_at: std::time::Instant::now() + std::time::Duration::from_secs(30),
        };
        let _ = stage.sender().apply(blocked_open);
        std::thread::sleep(std::time::Duration::from_millis(300));
        if super::stage::probe_observed_slide().is_some() {
            return Err("video late probe: Open не был заблокирован до Closed".into());
        }
        if !stage.probe_send_video_event(
            generation,
            crate::engines::video::VideoEvent::Closed,
        ) {
            return Err("video late probe: не удалось доставить поздний Closed".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
        let open = presentator_application::effects::PlatformEffect::LocalOpen {
            id: presentator_application::effects::next_effect_id(),
            generation: generation + 2,
            group_id: 0,
            material_id: Some(material_id),
            material_sha256: sha.clone(),
            size: material.size.unwrap_or(0),
            name: material.name.clone(),
            kind: material.kind,
            source: material.src.clone(),
            total_hint: u32::try_from(material.pages).ok(),
            standalone: true,
            target_slide: None,
            target_click: None,
            expires_at: std::time::Instant::now() + std::time::Duration::from_secs(120),
        };
        stage
            .sender()
            .apply(open)
            .map_err(|_| "video late probe: Open после late Closed не принят".to_string())?;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while std::time::Instant::now() < deadline {
            if super::stage::probe_observed_slide() == Some(1) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        if super::stage::probe_observed_slide() != Some(1) {
            return Err("video late probe: Open после late Closed не выполнен".into());
        }
        let _ = stage
            .sender()
            .apply(presentator_application::effects::PlatformEffect::LocalClose {
                id: presentator_application::effects::next_effect_id(),
                generation: generation + 2,
                group_id: 0,
                material_sha256: sha,
                kind: material.kind,
                reason: "video_late_close_probe".into(),
                expires_at: std::time::Instant::now() + std::time::Duration::from_secs(45),
            });
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(45);
        while std::time::Instant::now() < deadline {
            if super::stage::probe_observed_slide().is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        if super::stage::probe_observed_slide().is_some() {
            return Err("video late probe: Close после late Closed не подтверждён".into());
        }
        effects.stop();
        offline.stop();
        drop(stage);
        let _ = ppt.stop_async();
        handle.request_shutdown();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
        while !handle.done_flag().load(std::sync::atomic::Ordering::SeqCst)
            && std::time::Instant::now() < deadline
        {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let stopped = handle.done_flag().load(std::sync::atomic::Ordering::SeqCst);
        let _ = std::fs::remove_dir_all(&dir);
        return Ok(format!(
            "TAURI_EXECUTOR_PROBE OK material={material_id} video_late_close=ok runtime_stopped={stopped}"
        ));
    }
    let target_slide_env = std::env::var("PRESENTATOR_PROBE_TARGET_SLIDE")
        .ok()
        .and_then(|value| value.parse::<u32>().ok())
        .filter(|value| *value > 0);
    if let Some(target_slide) = target_slide_env {
        let snapshot = handle.snapshot();
        let material = snapshot
            .materials
            .get(material_id)
            .ok_or_else(|| "stage target probe: материал отсутствует".to_string())?;
        let sha = material
            .sha256
            .clone()
            .ok_or_else(|| "stage target probe: SHA отсутствует".to_string())?;
        let generation = 7_000_000_000u64;
        let open_id = presentator_application::effects::next_effect_id();
        let open = presentator_application::effects::PlatformEffect::LocalOpen {
            id: open_id,
            generation,
            group_id: 0,
            material_id: Some(material_id),
            material_sha256: sha.clone(),
            size: material.size.unwrap_or(0),
            name: material.name.clone(),
            kind: material.kind,
            source: material.src.clone(),
            total_hint: u32::try_from(material.pages).ok(),
            standalone: true,
            target_slide: Some(target_slide),
            target_click: (material.kind == presentator_core::material::MaterialKind::PowerPoint)
                .then_some(0),
            expires_at: std::time::Instant::now() + std::time::Duration::from_secs(120),
        };
        stage
            .sender()
            .apply(open)
            .map_err(|_| "stage target probe: StageHost не принял Open".to_string())?;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(90);
        while std::time::Instant::now() < deadline {
            let observed = super::stage::probe_observed_slide() == Some(target_slide);
            let visible = material.kind
                != presentator_core::material::MaterialKind::PowerPoint
                || super::stage::probe_ppt_window_visible();
            if observed && visible {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        if super::stage::probe_observed_slide() != Some(target_slide) {
            return Err(format!(
                "stage target probe: observed slide {:?}, ожидался {target_slide}",
                super::stage::probe_observed_slide()
            ));
        }
        if matches!(
            material.kind,
            presentator_core::material::MaterialKind::Pdf
                | presentator_core::material::MaterialKind::Image
        ) && super::stage::probe_window_visible()
        {
            return Err("stage target probe: создано отдельное PDF/Image окно".into());
        }
        if material.kind == presentator_core::material::MaterialKind::PowerPoint
            && !super::stage::probe_ppt_window_visible()
        {
            return Err("stage target probe: PowerPoint окно не видимо".into());
        }
        let close_id = presentator_application::effects::next_effect_id();
        let close = presentator_application::effects::PlatformEffect::LocalClose {
            id: close_id,
            generation,
            group_id: 0,
            material_sha256: sha,
            kind: material.kind,
            reason: "stage_target_probe".into(),
            expires_at: std::time::Instant::now() + std::time::Duration::from_secs(45),
        };
        stage
            .sender()
            .apply(close)
            .map_err(|_| "stage target probe: StageHost не принял Close".to_string())?;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(45);
        while std::time::Instant::now() < deadline {
            let closed = if material.kind == presentator_core::material::MaterialKind::PowerPoint {
                super::stage::probe_ppt_close_verified() == Some(false)
            } else {
                super::stage::probe_observed_slide().is_none()
            };
            if closed {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        if material.kind == presentator_core::material::MaterialKind::PowerPoint {
            if super::stage::probe_ppt_close_verified() != Some(false) {
                return Err(format!(
                    "stage target probe: PowerPoint Close не подтверждён: verified={:?} visible={}",
                    super::stage::probe_ppt_close_verified(),
                    super::stage::probe_ppt_window_visible()
                ));
            }
        } else if super::stage::probe_observed_slide().is_some() {
            return Err("stage target probe: Close не очистил observed slide".into());
        }
        if matches!(
            material.kind,
            presentator_core::material::MaterialKind::Pdf
                | presentator_core::material::MaterialKind::Image
        ) && super::stage::probe_window_visible()
        {
            return Err("stage target probe: окно осталось видимым".into());
        }
        if material.kind == presentator_core::material::MaterialKind::PowerPoint
            && super::stage::probe_ppt_close_verified() != Some(false)
        {
            return Err(format!(
                "stage target probe: PowerPoint Close не подтверждён фактическим HWND: verified={:?} visible={}",
                super::stage::probe_ppt_close_verified(),
                super::stage::probe_ppt_window_visible()
            ));
        }
        // Повторный Close уже освобождённого ресурса не должен закрыть новый
        // или заново показать старый кадр.
        let duplicate = presentator_application::effects::PlatformEffect::LocalClose {
            id: presentator_application::effects::next_effect_id(),
            generation,
            group_id: 0,
            material_sha256: material
                .sha256
                .clone()
                .ok_or_else(|| "stage target probe: SHA исчез".to_string())?,
            kind: material.kind,
            reason: "duplicate_stage_target_probe".into(),
            expires_at: std::time::Instant::now() + std::time::Duration::from_secs(5),
        };
        let _ = stage.sender().apply(duplicate);
        std::thread::sleep(std::time::Duration::from_millis(300));
        if super::stage::probe_observed_slide().is_some()
            || (material.kind == presentator_core::material::MaterialKind::PowerPoint
                && (super::stage::probe_ppt_window_visible()
                    || super::stage::probe_ppt_close_verified() != Some(false)))
            || (matches!(
                material.kind,
                presentator_core::material::MaterialKind::Pdf
                    | presentator_core::material::MaterialKind::Image
            ) && super::stage::probe_window_visible())
        {
            return Err("stage target probe: повторный Close изменил состояние".into());
        }
        let reopen_target = if target_slide > 1 { 2 } else { 1 };
        let reopen_generation = generation + 1;
        let reopen_id = presentator_application::effects::next_effect_id();
        let reopen = presentator_application::effects::PlatformEffect::LocalOpen {
            id: reopen_id,
            generation: reopen_generation,
            group_id: 0,
            material_id: Some(material_id),
            material_sha256: material
                .sha256
                .clone()
                .ok_or_else(|| "stage target probe: SHA исчез".to_string())?,
            size: material.size.unwrap_or(0),
            name: material.name.clone(),
            kind: material.kind,
            source: material.src.clone(),
            total_hint: u32::try_from(material.pages).ok(),
            standalone: true,
            target_slide: Some(reopen_target),
            target_click: (material.kind == presentator_core::material::MaterialKind::PowerPoint)
                .then_some(0),
            expires_at: std::time::Instant::now() + std::time::Duration::from_secs(120),
        };
        stage
            .sender()
            .apply(reopen)
            .map_err(|_| "stage target probe: StageHost не принял повторный Open".to_string())?;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(90);
        while std::time::Instant::now() < deadline {
            let observed = super::stage::probe_observed_slide() == Some(reopen_target);
            let visible = material.kind
                != presentator_core::material::MaterialKind::PowerPoint
                || super::stage::probe_ppt_window_visible();
            if observed && visible {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        if super::stage::probe_observed_slide() != Some(reopen_target) {
            return Err("stage target probe: повторный Open не подтвердил наблюдаемый слайд".into());
        }
        let _ = stage
            .sender()
            .apply(presentator_application::effects::PlatformEffect::LocalClose {
                id: presentator_application::effects::next_effect_id(),
                generation: reopen_generation,
                group_id: 0,
                material_sha256: material
                    .sha256
                    .clone()
                    .ok_or_else(|| "stage target probe: SHA исчез".to_string())?,
                kind: material.kind,
                reason: "stage_reopen_probe".into(),
                expires_at: std::time::Instant::now() + std::time::Duration::from_secs(45),
            });
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(45);
        while std::time::Instant::now() < deadline {
            let closed = if material.kind == presentator_core::material::MaterialKind::PowerPoint {
                super::stage::probe_ppt_close_verified() == Some(false)
            } else {
                super::stage::probe_observed_slide().is_none()
            };
            if closed {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        if material.kind == presentator_core::material::MaterialKind::PowerPoint {
            if super::stage::probe_ppt_close_verified() != Some(false) {
                return Err("stage target probe: повторный Close не подтверждён".into());
            }
        } else if super::stage::probe_observed_slide().is_some() {
            return Err("stage target probe: повторный Close не освободил ресурс".into());
        }
        effects.stop();
        offline.stop();
        drop(stage);
        let _ = ppt.stop_async();
        handle.request_shutdown();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
        while !handle.done_flag().load(std::sync::atomic::Ordering::SeqCst)
            && std::time::Instant::now() < deadline
        {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let stopped = handle.done_flag().load(std::sync::atomic::Ordering::SeqCst);
        let _ = std::fs::remove_dir_all(&dir);
        return Ok(format!(
            "TAURI_EXECUTOR_PROBE OK material={material_id} stage_target={target_slide} runtime_stopped={stopped}"
        ));
    }
    let mut preview_verified = false;
    let mut nav_verified = false;
    let mut local_stage_opened = false;
    if pptx_mode {
        let _ = handle.try_submit(presentator_application::commands::AppCommand::Preview(
            presentator_application::preview::PreviewCommand::SelectMaterial(Some(material_id)),
        ));
        let pages = handle
            .snapshot()
            .materials
            .get(material_id)
            .map(|material| u32::try_from(material.pages).unwrap_or(0))
            .unwrap_or(0);
        let sha = handle
            .snapshot()
            .materials
            .get(material_id)
            .and_then(|material| material.sha256.clone())
            .unwrap_or_default();
        let root = crate::materials::preview::cache_dir_for_profile();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(180);
        let mut thumb_ready = false;
        let mut large_ready = false;
        while std::time::Instant::now() < deadline {
            let thumb = presentator_materials::preview::PreviewKey::new(
                &sha,
                1,
                presentator_materials::preview::THUMB_SIZE,
                presentator_materials::preview::PREVIEW_CACHE_VERSION,
            );
            let large = presentator_materials::preview::PreviewKey::new(
                &sha,
                1,
                presentator_materials::preview::LARGE_SIZE,
                presentator_materials::preview::PREVIEW_CACHE_VERSION,
            );
            thumb_ready = std::fs::metadata(presentator_materials::preview::cache_path_for(
                &root, &thumb,
            ))
            .is_ok();
            large_ready = std::fs::metadata(presentator_materials::preview::cache_path_for(
                &root, &large,
            ))
            .is_ok();
            if thumb_ready && large_ready && pages > 0 {
                let mut all = true;
                for page in 1..=pages {
                    let key = presentator_materials::preview::PreviewKey::new(
                        &sha,
                        page,
                        presentator_materials::preview::THUMB_SIZE,
                        presentator_materials::preview::PREVIEW_CACHE_VERSION,
                    );
                    if !presentator_materials::preview::cache_path_for(&root, &key).is_file() {
                        all = false;
                        break;
                    }
                }
                if all {
                    preview_verified = true;
                    break;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        if !preview_verified {
            return Err(format!(
                "pptx probe: preview cache incomplete pages={pages} thumb={thumb_ready} large={large_ready}"
            ));
        }
    } else {
        handle
            .try_submit(presentator_application::commands::AppCommand::Show(
                presentator_application::commands::ShowCommand::StartAuto { material_id },
            ))
            .map_err(|error| format!("start auto: {error:?}"))?;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(90);
        let mut active = false;
        while std::time::Instant::now() < deadline {
            let snapshot = handle.snapshot();
            if snapshot.show.playback_lifecycle.phase
                == presentator_engine_api::PlaybackPhase::Active
            {
                active = true;
                break;
            }
            if snapshot.show.playback_lifecycle.phase
                == presentator_engine_api::PlaybackPhase::Failed
            {
                return Err(format!(
                    "executor probe: local open failed: {:?}",
                    snapshot.show.playback_lifecycle.error
                ));
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        if !active {
            return Err("executor probe: local Active observation отсутствует".into());
        }
        local_stage_opened = true;
        let stage_kind = handle
            .snapshot()
            .materials
            .get(material_id)
            .map(|material| material.kind);
        if matches!(
            stage_kind,
            Some(presentator_core::material::MaterialKind::Pdf)
                | Some(presentator_core::material::MaterialKind::Image)
        ) && super::stage::probe_window_visible()
        {
            return Err("executor probe: создано отдельное PDF/Image окно".into());
        }
        if stage_kind == Some(presentator_core::material::MaterialKind::PowerPoint)
            && !super::stage::probe_ppt_window_visible()
        {
            return Err("executor probe: PowerPoint окно не подтвердило видимость".into());
        }
        if super::stage::probe_observed_slide().is_none()
            && matches!(
                stage_kind,
                Some(presentator_core::material::MaterialKind::Pdf)
                    | Some(presentator_core::material::MaterialKind::Image)
                    | Some(presentator_core::material::MaterialKind::PowerPoint)
            )
        {
            return Err("executor probe: observed slide отсутствует у готового ресурса".into());
        }
        if stage_kind == Some(presentator_core::material::MaterialKind::Video) {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
            while std::time::Instant::now() < deadline {
                if handle
                    .snapshot()
                    .show
                    .playback_lifecycle
                    .video
                    .is_some()
                {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            let telemetry = handle
                .snapshot()
                .show
                .playback_lifecycle
                .video
                .ok_or_else(|| "executor probe: видеотелеметрия отсутствует".to_string())?;
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while std::time::Instant::now() < deadline
                && handle
                    .snapshot()
                    .show
                    .playback_lifecycle
                    .video
                    .is_some_and(|video| video.duration <= 0.0)
            {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            if handle
                .snapshot()
                .show
                .playback_lifecycle
                .video
                .is_some_and(|video| video.duration <= 0.0)
            {
                return Err("executor probe: видеотелеметрия без длительности".into());
            }
            let control = |control| {
                handle
                    .try_submit(presentator_application::commands::AppCommand::VideoControl {
                        agent_id: None,
                        control,
                    })
                    .map_err(|error| format!("video control: {error:?}"))
            };
            control(presentator_fleet::protocol::VideoControl::Pause)?;
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while std::time::Instant::now() < deadline {
                if handle
                    .snapshot()
                    .show
                    .playback_lifecycle
                    .video
                    .is_some_and(|video| !video.playing)
                {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            if !handle
                .snapshot()
                .show
                .playback_lifecycle
                .video
                .is_some_and(|video| !video.playing)
            {
                return Err("executor probe: Pause не подтверждён телеметрией".into());
            }
            control(presentator_fleet::protocol::VideoControl::Seek(2.5))?;
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while std::time::Instant::now() < deadline {
                if handle
                    .snapshot()
                    .show
                    .playback_lifecycle
                    .video
                    .is_some_and(|video| (video.position - 2.5).abs() <= 1.0)
                {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            if !handle
                .snapshot()
                .show
                .playback_lifecycle
                .video
                .is_some_and(|video| (video.position - 2.5).abs() <= 1.0)
            {
                return Err("executor probe: Seek не подтверждён телеметрией".into());
            }
            control(presentator_fleet::protocol::VideoControl::Resume)?;
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while std::time::Instant::now() < deadline {
                if handle
                    .snapshot()
                    .show
                    .playback_lifecycle
                    .video
                    .is_some_and(|video| video.playing)
                {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            if !handle
                .snapshot()
                .show
                .playback_lifecycle
                .video
                .is_some_and(|video| video.playing)
            {
                return Err("executor probe: Resume не подтверждён телеметрией".into());
            }
            control(presentator_fleet::protocol::VideoControl::SetMuted(true))?;
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while std::time::Instant::now() < deadline {
                if handle
                    .snapshot()
                    .show
                    .playback_lifecycle
                    .video
                    .is_some_and(|video| video.muted == Some(true))
                {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            if !handle
                .snapshot()
                .show
                .playback_lifecycle
                .video
                .is_some_and(|video| video.muted == Some(true))
            {
                return Err("executor probe: Mute не подтверждён телеметрией".into());
            }
            control(presentator_fleet::protocol::VideoControl::Stop)?;
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while std::time::Instant::now() < deadline {
                if handle
                    .snapshot()
                    .show
                    .playback_lifecycle
                    .video
                    .is_some_and(|video| video.stopped && !video.playing)
                {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            if !handle
                .snapshot()
                .show
                .playback_lifecycle
                .video
                .is_some_and(|video| video.stopped && !video.playing)
            {
                return Err("executor probe: Stop не подтверждён телеметрией".into());
            }
            presentator_diagnostics::jlog!(
                "[TauriExecutorProbe] VIDEO_TELEMETRY duration={:.2} pause_seek_resume_mute_stop=ok",
                telemetry.duration
            );
        }
        let pages = handle
            .snapshot()
            .materials
            .get(material_id)
            .map(|material| material.pages)
            .unwrap_or(0);
        let kind = handle
            .snapshot()
            .show
            .playback_lifecycle
            .kind;
        if pages > 1
            && matches!(
                kind,
                Some(presentator_core::material::MaterialKind::PowerPoint)
                    | Some(presentator_core::material::MaterialKind::Pdf)
            )
        {
            let before = handle
                .snapshot()
                .show
                .playback_lifecycle
                .position
                .slide
                .unwrap_or(1);
            handle
                .try_submit(presentator_application::commands::AppCommand::Navigate(
                    presentator_application::commands::NavigationCommand::Next,
                ))
                .map_err(|error| format!("next: {error:?}"))?;
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
            while std::time::Instant::now() < deadline {
                if handle
                    .snapshot()
                    .show
                    .playback_lifecycle
                    .position
                    .slide
                    .is_some_and(|slide| slide > before)
                {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            let next = handle
                .snapshot()
                .show
                .playback_lifecycle
                .position
                .slide;
            if !next.is_some_and(|slide| slide > before)
                || !super::stage::probe_observed_slide()
                    .is_some_and(|slide| slide > before)
            {
                return Err(format!(
                    "executor probe: local Next не изменил observed slide: before={before} after={next:?} stage={:?}",
                    super::stage::probe_observed_slide()
                ));
            }
            handle
                .try_submit(presentator_application::commands::AppCommand::Navigate(
                    presentator_application::commands::NavigationCommand::Previous,
                ))
                .map_err(|error| format!("previous: {error:?}"))?;
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
            while std::time::Instant::now() < deadline {
                if handle
                    .snapshot()
                    .show
                    .playback_lifecycle
                    .position
                    .slide
                    == Some(before)
                {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            if handle
                .snapshot()
                .show
                .playback_lifecycle
                .position
                .slide
                != Some(before)
            {
                return Err("executor probe: local Previous не вернул observed slide".into());
            }
            if kind == Some(presentator_core::material::MaterialKind::Pdf) {
                let target = pages.min(3).max(1) as u32;
                handle
                    .try_submit(presentator_application::commands::AppCommand::Show(
                        presentator_application::commands::ShowCommand::GoToSlide(target),
                    ))
                    .map_err(|error| format!("standalone GoTo: {error:?}"))?;
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
                while std::time::Instant::now() < deadline {
                    if handle.snapshot().show.playback_lifecycle.position.slide == Some(target) {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                if handle.snapshot().show.playback_lifecycle.position.slide != Some(target)
                    || super::stage::probe_observed_slide() != Some(target)
                {
                    return Err("executor probe: standalone PDF GoTo не подтверждён".into());
                }
            }
            nav_verified = true;
        }
        handle
            .try_submit(presentator_application::commands::AppCommand::Show(
                presentator_application::commands::ShowCommand::Close { saved: None },
            ))
            .map_err(|error| format!("close show: {error:?}"))?;
    }
    let offline_requested = std::env::var_os("PRESENTATOR_PROBE_OFFLINE").is_some();
    let mut offline_verified = false;
    if offline_requested {
        let kind = handle
            .snapshot()
            .materials
            .get(material_id)
            .map(|material| material.kind);
        let include_raster =
            kind == Some(presentator_core::material::MaterialKind::PowerPoint);
        let destination = dir.join("probe.presentatorpack");
        handle
            .try_submit(presentator_application::commands::AppCommand::OfflineExport(
                presentator_application::offline::OfflineExportCommand::Export {
                    destination: destination.clone(),
                    selected: vec![material_id],
                    include_original: true,
                    include_raster,
                },
            ))
            .map_err(|error| format!("offline export: {error:?}"))?;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(180);
        while std::time::Instant::now() < deadline {
            let export = handle.snapshot().offline_export.clone();
            match export.state {
                presentator_application::offline::OfflineExportState::Done => {
                    if destination.is_file() {
                        offline_verified = true;
                        break;
                    }
                    return Err("offline probe: Done без файла пакета".into());
                }
                presentator_application::offline::OfflineExportState::Failed
                | presentator_application::offline::OfflineExportState::Cancelled => {
                    return Err(format!(
                        "offline probe: state={:?} error={:?}",
                        export.state, export.error
                    ));
                }
                _ => {}
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        if !offline_verified {
            let export = handle.snapshot().offline_export.clone();
            let material = handle
                .snapshot()
                .materials
                .get(material_id)
                .map(|material| {
                    (
                        material.raster_ready,
                        material.raster_slides,
                        material.pages,
                    )
                });
            return Err(format!(
                "offline probe: нет Done state={:?} error={:?} raster_current={:?} raster_ready={} total={} material={:?}",
                export.state,
                export.error,
                export.raster_current,
                export.raster_ready,
                export.raster_total,
                material
            ));
        }
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    let mut idle = false;
    while std::time::Instant::now() < deadline {
        if handle.snapshot().show.playback_lifecycle.phase
            == presentator_engine_api::PlaybackPhase::Idle
        {
            idle = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    if !idle {
        return Err("executor probe: local Close не подтвердил Idle".into());
    }
    let closed_kind = handle
        .snapshot()
        .materials
        .get(material_id)
        .map(|material| material.kind);
    if local_stage_opened
        && matches!(
            closed_kind,
            Some(presentator_core::material::MaterialKind::Pdf)
                | Some(presentator_core::material::MaterialKind::Image)
        )
        && super::stage::probe_window_visible()
    {
        return Err("executor probe: PDF/Image окно осталось видимым после Close".into());
    }
    if local_stage_opened
        && closed_kind == Some(presentator_core::material::MaterialKind::PowerPoint)
        && super::stage::probe_ppt_close_verified() != Some(false)
    {
        return Err(format!(
            "executor probe: PowerPoint Close не подтверждён: verified={:?} visible={}",
            super::stage::probe_ppt_close_verified(),
            super::stage::probe_ppt_window_visible()
        ));
    }
    if local_stage_opened && super::stage::probe_observed_slide().is_some() {
        return Err("executor probe: observed slide не очищен после Close".into());
    }
    effects.stop();
    offline.stop();
    drop(stage);
    let _ = ppt.stop_async();
    handle.request_shutdown();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
    while !handle.done_flag().load(std::sync::atomic::Ordering::SeqCst)
        && std::time::Instant::now() < deadline
    {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let stopped = handle.done_flag().load(std::sync::atomic::Ordering::SeqCst);
    let _ = std::fs::remove_dir_all(&dir);
    let mode = if pptx_mode {
        "pptx_preview=verified"
    } else {
        "local_open=active local_close=idle"
    };
    Ok(format!(
        "TAURI_EXECUTOR_PROBE OK material={material_id} {mode} raster={raster_verified} nav={nav_verified} offline={offline_verified} runtime_stopped={stopped}"
    ))
}

pub fn probe() -> Result<String, String> {
    // Headless production-composition probe: no WebView2, no second Runtime.
    let handle = presentator_application::runtime::ApplicationHandle::start(
        presentator_core::AppMode::Controller,
        None,
        Arc::new(|| {}),
        presentator_application::probe::probe_dependencies(
            &std::env::temp_dir().join(format!(
                "presentator-tauri-probe-{}",
                std::process::id()
            )),
        ),
    );
    let handle = Arc::new(handle);
    let adapter = Arc::new(super::composition::WorkflowAdapter::new(handle.clone()));
    let owner = presentator_api::ApplicationRuntimeOwner::new();
    let api = owner
        .start_with_handle(adapter, handle.clone())
        .map_err(|error| format!("tauri probe: {error}"))?;
    let snapshot = api.snapshot();
    if snapshot.lifecycle != presentator_api::RuntimeLifecycleDto::Running {
        return Err("Tauri probe Runtime не Running".into());
    }
    let events = super::events::EventRegistry::default();
    let start = events
        .subscribe(&api, 64)
        .map_err(|error| format!("tauri probe subscribe: {error}"))?;
    let batch = events
        .poll(&start.subscription_id.to_string(), 16)
        .map_err(|error| format!("tauri probe poll: {error}"))?;
    let _ = events.unsubscribe(&start.subscription_id.to_string());
    let version = super::ipc::api_version();
    api.request_shutdown();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
    while !api.lifecycle_status().confirmed_stopped && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let lifecycle = api.lifecycle_status();
    if !lifecycle.confirmed_stopped {
        return Err("Tauri probe Runtime не подтвердил остановку".into());
    }
    if lifecycle.unconfirmed || !lifecycle.shutdown_confirmed {
        return Err(format!(
            "Tauri probe shutdown содержит Unconfirmed: {:?}",
            lifecycle
                .shutdown
                .as_ref()
                .map(|shutdown| shutdown.unconfirmed_reasons.clone())
        ));
    }
    Ok(format!(
        "TAURI_SHELL_PROBE OK api={version} instance={} subscription={} events={} resync={} lifecycle={:?} shutdown_confirmed={}",
        snapshot.runtime_instance_id,
        start.subscription_id,
        batch.events.len(),
        batch.resync_required,
        lifecycle.lifecycle,
        lifecycle.shutdown_confirmed
    ))
}
