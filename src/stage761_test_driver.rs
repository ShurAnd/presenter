//! Test-only command driver for the 7.6.1 crash campaign.
//!
//! Compiled only with the `stage761-test-driver` feature and active only in
//! `--lab` mode when `PRESENTATOR_STAGE761_COMMANDS` points to a command file.
//! It invokes the same `App` methods as the normal buttons/Cmd path; it is not
//! a second coordinator and is absent from the default production build.

use crate::fleet::protocol::VideoControl;
use crate::fleet::registry::AgentConnectionState;
use crate::*;
use std::io::Read;
use std::sync::atomic::{AtomicUsize, Ordering};

static OFFSET: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn tick(app: &mut App) {
    if !profile::is_lab() {
        return;
    }
    // Crash tests must not open a second PowerPoint preview document in the
    // same Office process that Agent uses for the running slideshow.
    app.preview_lab_auto = true;
    let Ok(path) = std::env::var("PRESENTATOR_STAGE761_COMMANDS") else {
        return;
    };
    let Ok(mut file) = std::fs::File::open(&path) else {
        return;
    };
    let mut text = String::new();
    if file.read_to_string(&mut text).is_err() {
        return;
    }
    let start = OFFSET.load(Ordering::SeqCst);
    if text.len() <= start {
        return;
    }
    let tail = &text[start..];
    let Some(end) = tail.rfind('\n') else {
        return;
    };
    let complete = &tail[..=end];
    OFFSET.store(start + complete.len(), Ordering::SeqCst);
    for line in complete.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let result = execute(app, line);
        jlog!("[Stage761] DRIVER command={line:?} result={result}");
    }
}

fn execute(app: &mut App, line: &str) -> String {
    let (command, argument) = match line.split_once(' ') {
        Some((command, argument)) => (command.trim(), argument.trim()),
        None => (line, "")
    };
    match command {
        "start_server" => {
            let ctx = app.ctx.clone();
            app.fleet_controller_start(&ctx);
            "start_server".into()
        }
        "select_all_agents" => {
            let ids: Vec<String> = app
                .fleet
                .registry
                .agents()
                .iter()
                .filter(|record| record.state == AgentConnectionState::Online)
                .map(|record| record.agent_id.clone())
                .collect();
            if ids.is_empty() {
                return "selected=0".into();
            }
            let _ = app.submit_show(crate::application::commands::ShowCommand::SelectAll {
                agent_ids: ids.clone(),
                selected: true,
            });
            format!("selected={}", ids.len())
        }
        "clear_agents" => {
            let _ = app.submit_show(crate::application::commands::ShowCommand::SelectAll {
                agent_ids: Vec::new(),
                selected: false,
            });
            let ids = app
                .fleet
                .registry
                .agents()
                .iter()
                .map(|record| record.agent_id.clone())
                .collect();
            let _ = app.submit_show(crate::application::commands::ShowCommand::SelectAll {
                agent_ids: ids,
                selected: false,
            });
            "cleared".into()
        }
        "add" => {
            let path = std::path::PathBuf::from(argument);
            if !path.is_file() {
                return format!("missing={argument:?}");
            }
            let ctx = app.ctx.clone();
            app.add_files(vec![path], &ctx);
            format!("added={argument:?}")
        }
        "open" => {
            if app.recovery_blocks_show() {
                return "rejected=recovery_prompt".into();
            }
            let Some(item) = app
                .session
                .items
                .iter()
                .find(|item| matches!(item.status, Status::Ready) && item.name.contains(argument))
            else {
                return format!("rejected=item_not_ready arg={argument:?}");
            };
            let id = item.id;
            let name = item.name.clone();
            app.ui.selected = Some(id);
            app.fleet_open_selected_presentation();
            app.preview_group_source = None;
            app.preview_select_intent(None);
            format!(
                "item={id} active={}",
                app.show.active().is_some_and(|active| active.material.name == name)
            )
        }
        "continue" => {
            if app.recovery_prompt().is_some() {
                app.fleet_recovery_continue(false);
                app.preview_group_source = None;
                app.preview_select_intent(None);
                "continued".into()
            } else {
                "no_prompt".into()
            }
        }
        "finish_recovery" => {
            if app.recovery_prompt().is_some() {
                app.fleet_recovery_continue(true);
                app.preview_group_source = None;
                app.preview_select_intent(None);
                "finishing".into()
            } else {
                "no_prompt".into()
            }
        }
        "next" => {
            app.show_next();
            "next".into()
        }
        "prev" => {
            app.show_prev();
            "prev".into()
        }
        "goto" => match argument.parse::<u32>() {
            Ok(slide) => {
                app.show_go_to(slide);
                format!("goto={slide}")
            }
            Err(_) => "bad_slide".into()
        },
        "close" => {
            let ok = app.fleet_close_presentations();
            format!("close_sent={ok}")
        }
        "video" => {
            let control = match argument {
                "start" => VideoControl::Start,
                "pause" => VideoControl::Pause,
                "resume" => VideoControl::Resume,
                "stop" => VideoControl::Stop,
                "restart" => VideoControl::Restart,
                "mute" => VideoControl::SetMuted(true),
                "unmute" => VideoControl::SetMuted(false),
                _ => return "bad_video_control".into()
            };
            match app.fleet_video_control(control, None) {
                Ok(()) => format!("video={argument}"),
                Err(error) => format!("video_error={error}")
            }
        }
        "chairman" => {
            let Some(record) = app
                .fleet
                .registry
                .agents()
                .iter()
                .find(|record| {
                    record.state == AgentConnectionState::Online
                        && (argument.is_empty()
                            || record.agent_id.contains(argument)
                            || record.name.contains(argument))
                })
            else {
                return "chairman_agent_not_found".into();
            };
            let agent_id = record.agent_id.clone();
            app.show_assign_chairman(&agent_id);
            format!("chairman_candidate={agent_id}")
        }
        "capture" => {
            app.show_capture_control();
            "capture".into()
        }
        "restore_all" => {
            app.show_restore_all();
            "restore_all".into()
        }
        "state" => state(app),
        "mark" => {
            jlog!("[Stage761] MARK {argument}");
            "marked".into()
        }
        other => format!("unknown={other}")
    }
}

fn state(app: &App) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "server={} agents={} ",
        app.fleet.controller.handle.is_some(),
        app.fleet.registry.agents().len()
    ));
    for record in app.fleet.registry.agents() {
        out.push_str(&format!(
            "agent[id={} name={:?} session={} state={} remote={} anim={} video={} chair={} ack={}] ",
            record.agent_id,
            record.name,
            record.session_id,
            record.state.label(),
            record.capabilities.remote_show,
            record.capabilities.slide_animations,
            record.capabilities.video,
            record.capabilities.supports_chairman_control(),
            record.capabilities.supports_chairman_ack()
        ));
    }
    out.push_str(&format!("control={:?} ", app.show.control_source()));
    if let Some(active) = app.show.active() {
        out.push_str(&format!(
            "active[group={} material={:?} sha={} target={:?} click={:?}/{:?} closing={} chairman_appointment={:?}] ",
            active.group_id,
            active.material.name,
            active.material.sha256,
            active.target_slide,
            active.target_click,
            active.target_click_count,
            active.closing,
            app.show.chairman_appointment()
        ));
        for (agent_id, participant) in &active.participants {
            out.push_str(&format!(
                "participant[id={} show={} session={} phase={:?} pos={:?} click={:?}/{:?} mode={:?} actual_mode={:?} online={} local_closed={} pending={} recovery={:?}] ",
                agent_id,
                participant.show_id,
                participant.session_id,
                participant.phase,
                participant.current_position,
                participant.current_click,
                participant.current_click_count,
                participant.display_mode,
                participant.actual_display_mode,
                participant.online,
                participant.locally_closed,
                participant.pending.as_ref().map_or_else(
                    || "none".to_string(),
                    |pending| format!(
                        "{}:{}:err={:?}",
                        pending.operation_id, pending.target_slide, pending.error
                    )
                ),
                participant.recovery.as_ref().map(|recovery| recovery.phase)
            ));
        }
    } else {
        out.push_str("active=none ");
    }
    out.push_str(&format!(
        "retired={} ",
        app.show.retired().count()
    ));
    if let Some(saved) = app.recovery_prompt() {
        out.push_str(&format!(
            "recovery[phase={:?} material={:?} sha={} position={:?} click={:?}/{:?} participants={} retired={}] ",
            saved.phase,
            saved.material.name,
            saved.material.sha256,
            saved.position,
            saved.click_index,
            saved.click_count,
            saved.participants.len(),
            saved.retired.len()
        ));
    } else {
        out.push_str("recovery=none ");
    }
    if let Some(show) = &app.session.show {
        out.push_str(&format!(
            "local[item={} gen={} page={} pages={}] ",
            show.id, show.gen, show.page, show.pages
        ));
    }
    out
}
