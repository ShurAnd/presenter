use super::*;

#[test]
fn command_switches_to_remote_state_when_connected() {
    let mut a = test_app();
    a.ui.status = "local".into();
    a.net.remote.message = "remote".into();
    assert_eq!(a.view().message, "local");
    a.net.connected = true;
    assert_eq!(a.view().message, "remote");
    a.net.connected = false;
    assert_eq!(a.view().message, "local");
}

#[test]
fn command_restore_focus_without_active_slideshow_is_safe() {
    let mut a = test_app();
    a.apply(Cmd::RestorePptFocus);
    assert!(a.ui.status.contains("Фокус недоступен"));
    assert_eq!(a.ppt.focus, PptFocus::Unknown);
    assert!(a.ppt.focus_restore_deadline.is_none());
}

#[test]
fn command_restore_stage_focus_requests_focus_for_active_pdf_without_reopening_it() {
    let mut a = test_app();
    open_pdf(&mut a, 901, 4);
    a.stage.sent = Some((true, true));
    let generation = a.session.show_gen;
    a.apply(Cmd::RestoreStageFocus);
    assert!(matches!(&a.ppt.focus, PptFocus::Restoring { .. }));
    assert!(a.ppt.focus_restore_deadline.is_some());
    assert!(a.stage.sent.is_none(), "next stage frame must issue a native Focus command");
    assert_eq!(a.session.show_gen, generation);
    assert_eq!(a.session.show.as_ref().unwrap().id, 901);
}

#[test]
fn command_restore_stage_focus_accepts_video_without_restarting_playback() {
    let mut a = test_app();
    stage8_video(&mut a, 902);
    a.stage.sent = Some((true, true));
    let generation = a.session.show_gen;
    a.apply(Cmd::RestoreStageFocus);
    assert!(a.stage.sent.is_none());
    assert!(matches!(a.ppt.focus, PptFocus::Restoring { .. }));
    assert_eq!(a.session.show_gen, generation);
    assert_eq!(a.session.show.as_ref().unwrap().id, 902);
}

#[test]
fn network_port_accepts_trimmed_numbers_and_maximum_port() {
    for (value, expected) in [(" 1 ", 1u16), (" 14999  ", 14999), ("65535", 65535)] {
        let mut a = test_app();
        a.cfg.port = value.into();
        a.ui.net_status = "untouched".into();
        assert_eq!(a.port(), Some(expected));
        assert_eq!(a.ui.net_status, "untouched");
    }
}

#[test]
fn network_port_rejects_zero_overflow_and_invalid_input() {
    for value in ["", " ", "0", "65536", "999999999999999999", "-2", "12.5", "abc"] {
        let mut a = test_app();
        a.cfg.port = value.into();
        assert_eq!(a.port(), None, "accepted invalid port {value:?}");
        assert_eq!(a.ui.net_status, "Неверный порт");
        assert!(a.net.client.is_none());
    }
}

#[test]
fn network_reserve_requires_an_exact_selected_key() {
    let mut a = test_app();
    a.cfg.servers.push(saved_server("Backup", "10.0.0.2", "15000", "secret"));
    assert!(a.reserve_server().is_none());
    a.cfg.reserve = "10.0.0.3:15000".into();
    assert!(a.reserve_server().is_none());
}

#[test]
fn network_reserve_excludes_the_current_connection_even_with_whitespace() {
    let mut a = test_app();
    a.cfg.ip = " 10.0.0.1 ".into();
    a.cfg.port = " 14999 ".into();
    a.cfg.servers.push(saved_server("Current", " 10.0.0.1", "14999 ", "secret"));
    a.cfg.reserve = "10.0.0.1:14999".into();
    assert!(a.reserve_server().is_none());
}

#[test]
fn network_reserve_selects_other_host_and_preserves_credentials() {
    let mut a = test_app();
    a.cfg.servers.push(saved_server("Current", "127.0.0.1", "14999", "old"));
    a.cfg.servers.push(saved_server("Backup", "10.0.0.2", "15000", "keep this"));
    a.cfg.reserve = "10.0.0.2:15000".into();
    let s = a.reserve_server().expect("selected backup must exist");
    assert_eq!(s.ip, "10.0.0.2");
    assert_eq!(s.port, "15000");
    assert_eq!(s.password, "keep this");
    assert_eq!(s.name, "Backup");
}

#[test]
fn network_reserve_distinguishes_servers_with_identical_labels() {
    let mut a = test_app();
    a.cfg.servers.push(saved_server("Auditorium", "10.1.1.1", "15001", "one"));
    a.cfg.servers.push(saved_server("Auditorium", "10.1.1.2", "15001", "two"));
    a.cfg.reserve = "10.1.1.2:15001".into();
    assert_eq!(a.reserve_server().unwrap().password, "two");
}

#[test]
fn network_disconnect_clears_remote_state_and_pending_reconnect() {
    let (mut a, mut rx) = mock_connected_client();
    a.net.remote.active = Some(42);
    a.net.remote.message = "remote state".into();
    a.net.lost = Some("connection lost".into());
    a.net.reconnect = Some((2, Instant::now()));
    a.disconnect();
    assert!(a.net.client.is_none());
    assert!(!a.net.connected);
    assert!(a.net.remote.active.is_none());
    assert!(a.net.remote.items.is_empty());
    assert_eq!(a.net.remote.message, "");
    assert!(a.net.lost.is_none());
    assert!(a.net.reconnect.is_none());
    assert!(rx.try_recv().is_err());
}

#[test]
fn network_toggle_client_disconnects_existing_handle_without_dialing() {
    let (mut a, _rx) = mock_connected_client();
    a.cfg.port = "invalid".into();
    let ctx = a.ctx.clone();
    a.toggle_client(&ctx);
    assert!(a.net.client.is_none());
    assert!(!a.net.connected);
    assert_eq!(a.ui.net_status, "Отключено");
}

#[test]
fn network_toggle_client_does_not_connect_with_invalid_port() {
    let mut a = test_app();
    a.cfg.port = "0".into();
    let ctx = a.ctx.clone();
    a.toggle_client(&ctx);
    assert!(a.net.client.is_none());
    assert_eq!(a.ui.net_status, "Неверный порт");
}

#[test]
fn network_resume_waits_for_a_matching_remote_filename() {
    let (mut a, mut rx) = mock_connected_client();
    a.net.resume = Some(resume("Slides.pdf", 3, None));
    a.net.remote.items.push(ItemInfo { id: 1, name: "Other.pdf".into(), ready: true, ..Default::default() });
    a.continue_resume();
    assert_eq!(a.net.resume.as_ref().unwrap().opened, None);
    assert!(rx.try_recv().is_err());
    a.net.remote.items.push(ItemInfo { id: 2, name: "Slides.pdf".into(), ready: true, ..Default::default() });
    a.continue_resume();
    assert_eq!(a.net.resume.as_ref().unwrap().opened, Some(2));
    assert!(matches!(rx.try_recv(), Ok(CliReq::Cmd(Cmd::Open { id: 2 }))));
}

#[test]
fn network_resume_does_not_open_a_remote_file_still_preparing() {
    let (mut a, mut rx) = mock_connected_client();
    a.net.resume = Some(resume("Slides.pdf", 0, None));
    a.net.remote.items.push(ItemInfo { id: 18, name: "Slides.pdf".into(), ready: false, ..Default::default() });
    a.continue_resume();
    assert_eq!(a.net.resume.as_ref().unwrap().opened, None);
    assert!(rx.try_recv().is_err());
    a.net.remote.items[0].ready = true;
    a.continue_resume();
    assert!(matches!(rx.try_recv(), Ok(CliReq::Cmd(Cmd::Open { id: 18 }))));
    assert_eq!(a.net.resume.as_ref().unwrap().opened, Some(18));
}

#[test]
fn network_resume_open_command_is_issued_once_while_awaiting_activation() {
    let (mut a, mut rx) = mock_connected_client();
    a.net.resume = Some(resume("deck.pdf", 6, None));
    a.net.remote.items.push(ItemInfo { id: 31, name: "deck.pdf".into(), ready: true, ..Default::default() });
    a.continue_resume();
    assert!(matches!(rx.try_recv(), Ok(CliReq::Cmd(Cmd::Open { id: 31 }))));
    a.continue_resume();
    assert!(rx.try_recv().is_err(), "must not re-open a pending presentation");
}

#[test]
fn network_resume_ignores_unrelated_active_presentation() {
    let (mut a, mut rx) = mock_connected_client();
    a.net.resume = Some(resume("deck.pdf", 8, Some(31)));
    a.net.remote.active = Some(99);
    a.continue_resume();
    assert_eq!(a.net.resume.as_ref().unwrap().opened, Some(31));
    assert!(rx.try_recv().is_err());
}

#[test]
fn network_resume_restores_slide_only_after_expected_presentation_appears() {
    let (mut a, mut rx) = mock_connected_client();
    a.net.resume = Some(resume("deck.pdf", 5, Some(31)));
    a.net.remote.active = Some(31);
    a.continue_resume();
    assert!(a.net.resume.is_none());
    assert!(a.ui.status.contains("deck.pdf"));
    assert!(a.ui.status.contains("слайд 6"));
    assert!(matches!(rx.try_recv(), Ok(CliReq::Cmd(Cmd::GoTo { page: 5 }))));
    assert!(rx.try_recv().is_err());
}

#[test]
fn network_resume_does_not_seek_when_remote_active_item_is_video() {
    let (mut a, mut rx) = mock_connected_client();
    a.net.resume = Some(resume("clip.mp4", 77, Some(21)));
    a.net.remote.active = Some(21);
    a.net.remote.video = Some(VideoInfo { state: VideoState::Armed, pos: 0, dur: 120 });
    a.continue_resume();
    assert!(a.net.resume.is_none());
    assert!(rx.try_recv().is_err(), "video resume must not issue slide navigation");
}

#[test]
fn network_resume_at_first_slide_needs_no_navigation_command() {
    let (mut a, mut rx) = mock_connected_client();
    a.net.resume = Some(resume("deck.pdf", 0, Some(31)));
    a.net.remote.active = Some(31);
    a.continue_resume();
    assert!(a.net.resume.is_none());
    assert!(a.ui.status.contains("слайд 1"));
    assert!(rx.try_recv().is_err());
}

#[test]
fn network_old_remote_without_live_pings_does_not_report_communication_alarm() {
    let mut a = test_app();
    a.net.connected = true;
    a.net.remote_live = false;
    a.net.last_seen = Some(Instant::now() - Duration::from_secs(90));
    let (level, rows) = a.health_rows();
    assert_eq!(level, health::Level::Ok);
    assert!(rows.is_empty());
}

#[test]
fn network_live_remote_connection_reports_stale_heartbeat() {
    let mut a = test_app();
    a.net.connected = true;
    a.net.remote_live = true;
    a.net.last_seen = Some(Instant::now() - Duration::from_secs(8));
    let (level, rows) = a.health_rows();
    assert_eq!(level, health::Level::Bad);
    assert!(rows.iter().any(|r| r.name == "Связь с сервером" && r.level == health::Level::Bad));
}

#[test]
fn network_remote_health_becomes_bad_when_metrics_stop_arriving() {
    let mut a = test_app();
    a.net.connected = true;
    a.net.remote_live = true;
    a.net.remote_health = Some(healthy_snapshot());
    a.net.health_at = Some(Instant::now() - Duration::from_secs(8));
    a.net.last_seen = Some(Instant::now());
    let (level, rows) = a.health_rows();
    assert_eq!(level, health::Level::Bad);
    assert!(rows.iter().any(|r| r.name == "Программа на сервере" && r.level == health::Level::Bad));
}

#[test]
fn network_disconnected_uses_local_health_without_fake_network_row() {
    let mut a = test_app();
    a.net.connected = false;
    a.net.local_health = Some(healthy_snapshot());
    a.net.remote_live = true;
    a.net.last_seen = Some(Instant::now() - Duration::from_secs(60));
    let (level, rows) = a.health_rows();
    assert_eq!(level, health::Level::Ok);
    assert!(rows.iter().any(|r| r.name == "Программа на сервере"));
    assert!(!rows.iter().any(|r| r.name == "Связь с сервером"));
}

#[test]
fn stage_remote_client_does_not_minimize_local_main_window() {
    let mut a = test_app();
    a.stage.visible = true;
    a.net.connected = true;
    let ctx = a.ctx.clone();
    a.minimize_for_stage(&ctx);
    assert!(!a.stage.main_minimized);
    assert!(!a.stage.was_up);
}

#[test]
fn stage_double_escape_first_restores_background_then_hides_scene() {
    let mut a = test_app();
    a.stage.visible = true;
    a.stage.screen = Screen::Clock;
    a.esc_press();
    a.esc_press();
    assert_eq!(a.stage.screen, Screen::Background);
    assert!(a.stage.visible);
    assert!(a.stage.esc_at.is_none());
    a.esc_press();
    a.esc_press();
    assert!(!a.stage.visible);
    assert!(a.stage.esc_at.is_none());
}

#[test]
fn ui_timer_extra_zero_locally_and_elapsed_on_remote() {
    let mut a = test_app();
    assert_eq!(a.timer_extra(), 0);
    a.net.connected = true;
    a.stage.remote_at = Instant::now() - Duration::from_millis(70);
    assert!(a.timer_extra() >= 60);
}

#[test]
fn ui_goto_number_forwards_remote_command_without_changing_local_show() {
    let (mut a, mut rx) = mock_connected_client();
    a.net.remote = stage7_remote_pdf(4, 9);
    let view = a.view();
    a.goto_number("9", &view);
    assert!(matches!(rx.try_recv(), Ok(CliReq::Cmd(Cmd::GoTo { page: 8 }))));
    assert!(a.session.show.is_none());
}

#[test]
fn ui_remote_only_group_supports_next_prev_goto_and_typed_navigation() {
    let mut a = test_app();
    let file = fleet::protocol::FileMeta { sha256: "a".repeat(64), size: 1, name: "deck.pptx".into() };
    a.show_control.start(1, file.clone(), vec![show_coordinator::ParticipantSeed {
        agent_id: "agent-a".into(), session_id: 7, show_id: 10, slide_sync: true, chairman_control: false, raster_show: false, chairman_ack: false,
    }]);
    let mut status = fleet::protocol::PresentationStatus::idle();
    status.session_id = 7;
    status.show_id = 10;
    status.phase = fleet::protocol::PresentationPhase::Shown;
    status.current_slide = Some(1);
    status.total_slides = Some(10);
    status.state_seq = 1;
    status.file = Some(file);
    a.show_control.on_status("agent-a", &status, Instant::now());

    a.act(Cmd::Next);
    assert_eq!(a.show_control.active().unwrap().target_slide, 2);
    assert!(a.session.show.is_none());
    a.act(Cmd::Prev);
    assert_eq!(a.show_control.active().unwrap().target_slide, 1);
    let view = a.view();
    assert!(view.active.is_none());
    a.goto_number("7", &view);
    assert_eq!(a.show_control.active().unwrap().target_slide, 7);
    a.goto_number("11", &view);
    assert_eq!(a.show_control.active().unwrap().target_slide, 7);
    assert!(a.ui.status.contains("Нет слайда"));
    assert!(a.goto_typed("8", true, &view));
    assert_eq!(a.show_control.active().unwrap().target_slide, 8);
}

#[test]
fn controller_help_has_no_legacy_network_workflow() {
    assert!(
        !ui::HELP.iter().any(|(title, _)| title.contains("Сеть")),
        "справка не предлагает старую сетевую вкладку"
    );
    assert!(
        !ui::HELP
            .iter()
            .flat_map(|(_, rows)| rows.iter())
            .any(|(_, text)| text.contains("Резервный сервер") || text.contains("Запустить сервер")),
        "справка не предлагает классический сервер"
    );
}

#[test]
fn controller_starts_without_legacy_network_services() {
    let mut a = test_app();
    a.cfg.ip = "10.0.0.2".into();
    a.cfg.port = "15001".into();
    a.cfg.reserve = "10.0.0.2:15001".into();
    a.cfg.servers = vec![saved_server("Старый сервер", "10.0.0.2", "15001", "secret")];
    a.net.autostart = true;
    assert!(a.net.server.is_none(), "классический сервер не стартует");
    assert!(a.net.client.is_none(), "классический клиент не подключается");
    assert!(!a.net.server_online);
    assert!(!a.net.connected);
    assert!(a.fleet.controller.handle.is_none(), "Fleet также не стартует автоматически");
}

#[test]
fn ui_draw_top_bar_on_client_and_local_server() {
    let mut a = test_app();
    stage7_frame(&mut a, |a, ui, _| a.top_bar(ui));
    let (mut a, _rx) = mock_connected_client();
    a.net.remote = stage7_remote_pdf(1, 4);
    a.net.remote.audio.tracks = vec![net::TrackInfo { id: 11, name: "Трек".into() }];
    a.net.remote.audio.current = Some(11);
    a.net.remote.audio.state = AudioState::Playing;
    stage7_frame(&mut a, |a, ui, state| {
        a.top_bar(ui);
        a.tab_row(ui, state);
    });
}

#[test]
fn ui_keyboard_navigation_works_for_remote_group_without_local_show() {
    let mut state = stage7_remote_pdf(0, 10);
    state.active = None;
    let ctx = egui::Context::default();
    let mut raw = egui::RawInput::default();
    raw.events = [egui::Key::ArrowDown, egui::Key::ArrowUp, egui::Key::Home].iter().map(|&key| {
        egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }
    }).collect();
    let mut cmds = Vec::new();
    let _ = ctx.run(raw, |ctx| cmds = nav_keys(ctx, &state, true));
    assert!(cmds.iter().any(|cmd| matches!(cmd, Cmd::Next)));
    assert!(cmds.iter().any(|cmd| matches!(cmd, Cmd::Prev)));
    assert!(cmds.iter().any(|cmd| matches!(cmd, Cmd::GoTo { page: 0 })));
}

#[test]
fn stage8_ppt_focus_expired_restore_reports_failure_without_valid_window() {
    let mut a = test_app(); stage8_ppt(&mut a, 7);
    a.ppt.focus = PptFocus::Restoring { window: "other".into() };
    a.ppt.focus_restore_deadline = Some(Instant::now() - Duration::from_secs(1));
    a.ppt.focus_polled = Instant::now() - Duration::from_secs(1);
    let ctx = a.ctx.clone(); a.tick_ppt_focus(&ctx);
    assert_eq!(a.ppt.focus, PptFocus::RestoreFailed { window: "other".into() });
    assert!(a.ppt.focus_restore_deadline.is_none());
}

#[test]
fn stage8_client_rtt_and_health_restore_live_telemetry() {
    let mut a = test_app();
    stage8_client(&mut a, CliEvent::Rtt(88));
    assert_eq!(a.net.rtt, Some(88)); assert!(a.net.remote_live);
    stage8_client(&mut a, CliEvent::Health(health::HealthInfo { cpu: 12.0, ..Default::default() }));
    assert_eq!(a.net.remote_health.as_ref().unwrap().cpu, 12.0);
    assert!(a.net.health_at.is_some());
}

#[test]
fn stage8_client_state_updates_active_item_and_last_show() {
    let mut a = test_app(); a.net.connected = true;
    let remote = StateMsg {
        items: vec![ItemInfo { id: 51, name: "music.pdf".into(), kind: "PDF".into(), ready: true, ..Default::default() }],
        active: Some(51), page: 4, message: "remote message".into(),
        version: env!("CARGO_PKG_VERSION").into(), ..Default::default()
    };
    stage8_client(&mut a, CliEvent::State(remote));
    assert!(a.ui.got_state);
    assert_eq!(a.session.last_show, Some(("music.pdf".into(), 4)));
    assert_eq!(a.ui.status, "remote message");
}

#[test]
fn stage8_client_close_after_connection_schedules_reconnect() {
    let mut a = test_app(); a.net.connected = true;
    stage8_client(&mut a, CliEvent::Closed("connection lost".into()));
    assert!(!a.net.connected);
    assert!(a.net.lost.is_some());
    assert!(a.net.reconnect.is_some());
    assert!(a.net.remote.items.is_empty());
    assert!(!a.net.remote_live);
}

#[test]
fn stage8_client_bad_password_disables_retries() {
    let mut a = test_app(); a.net.connected = true;
    stage8_client(&mut a, CliEvent::Closed("Неверный пароль".into()));
    assert!(a.net.reconnect.is_none());
    assert_eq!(a.ui.net_status, "Неверный пароль");
}

#[test]
fn stage8_client_voluntary_disconnect_leaves_no_alarm() {
    let mut a = test_app(); a.net.connected = true;
    stage8_client(&mut a, CliEvent::Closed(String::new()));
    assert!(a.net.lost.is_none());
    assert!(a.net.reconnect.is_none());
    assert_eq!(a.ui.net_status, "Отключено");
}

#[test]
fn stage8_client_thumbnail_is_accepted_only_for_current_remote_show() {
    let mut a = test_app(); a.net.connected = true;
    a.net.remote.active = Some(7);
    stage8_client(&mut a, CliEvent::Thumb { id: 8, page: 0, image: stage8_img() });
    assert!(a.render.previews.is_empty());
    stage8_client(&mut a, CliEvent::Thumb { id: 7, page: 1, image: stage8_img() });
    assert!(a.render.previews.contains_key(&(7, 1)));
}

#[test]
fn stage8_server_failed_and_client_count_are_reported() {
    let mut a = test_app();
    stage8_server(&mut a, SrvEvent::Clients(4));
    assert_eq!(a.net.clients, 4);
    stage8_server(&mut a, SrvEvent::Failed("occupied port".into()));
    assert!(!a.net.server_online);
    assert!(a.ui.net_status.contains("occupied port"));
}

#[test]
fn stage8_server_detects_old_protocol_client() {
    let mut a = test_app();
    stage8_server(&mut a, SrvEvent::Hello { version: String::new() });
    assert!(a.ui.status.contains("обновите"));
    a.ui.status.clear();
    stage8_server(&mut a, SrvEvent::Hello { version: env!("CARGO_PKG_VERSION").into() });
    assert!(a.ui.status.is_empty());
}

#[test]
fn stage8_server_does_not_execute_commands_without_server() {
    let mut a = test_app(); a.session.items.push(pdf_item(1, 3));
    stage8_server(&mut a, SrvEvent::Cmd(Cmd::Clear));
    assert_eq!(a.session.items.len(), 1);
}

#[test]
fn stage19_focus_loss_and_recovery_cover_pdf_video_and_image() {
    for kind in ["PDF", "VIDEO", "IMAGE"] {
        let mut a = test_app();
        open_pdf(&mut a, 991, 4);
        if kind == "VIDEO" { stage8_video(&mut a, 991); }
        if kind == "IMAGE" { a.session.show.as_mut().unwrap().kind = ShowKind::Image(None); }
        assert!(a.show_uses_stage_focus());
        a.cfg.windowed = true; // оконный режим: только ручное восстановление
        let now = Instant::now();
        a.handle_focus_probe(ppt::FocusProbe::Focused, now, 0, true);
        assert_eq!(a.local_state().ppt_focus, PptFocus::Ok);
        a.handle_focus_probe(ppt::FocusProbe::Away { hwnd: 123, title: "Office".into() }, now, 0, true);
        a.handle_focus_probe(
            ppt::FocusProbe::Away { hwnd: 123, title: "Office".into() },
            now + Duration::from_millis(350),
            0,
            true,
        );
        assert_eq!(a.local_state().ppt_focus, PptFocus::Lost { window: "Office".into() });
        a.apply(Cmd::RestoreFocus);
        assert!(matches!(a.local_state().ppt_focus, PptFocus::Restoring { .. }));
        a.handle_focus_probe(ppt::FocusProbe::Focused, now, 0, true);
        a.handle_focus_probe(ppt::FocusProbe::Focused, now + Duration::from_millis(350), 0, true);
        assert_eq!(a.local_state().ppt_focus, PptFocus::Ok);
        assert!(a.ppt.focus_restore_deadline.is_none());
    }
}

#[test]
fn stage19_restore_timeout_is_reported_and_unknown_is_not_ok() {
    let mut a = test_app();
    open_pdf(&mut a, 992, 3);
    a.apply(Cmd::RestoreFocus);
    a.handle_focus_probe(ppt::FocusProbe::Unknown, Instant::now() + Duration::from_secs(3), 0, true);
    assert!(matches!(a.local_state().ppt_focus, PptFocus::RestoreFailed { .. }));
    a.handle_focus_probe(ppt::FocusProbe::Unknown, Instant::now(), 0, true);
    assert_eq!(a.local_state().ppt_focus, PptFocus::Unknown);
}

#[test]
fn stage19_operator_focus_poll_preserves_remote_server_state() {
    let mut a = test_app();
    a.net.connected = true;
    a.net.remote.active = Some(993);
    a.net.remote.ppt_focus = PptFocus::Lost { window: "Server Office".into() };
    a.ppt.focus = PptFocus::Ok;
    let ctx = a.ctx.clone();
    a.tick_ppt_focus(&ctx);
    assert_eq!(a.view().ppt_focus, PptFocus::Lost { window: "Server Office".into() });
    a.act(Cmd::RestoreFocus); // absent client must never dispatch locally
    assert_eq!(a.ppt.focus, PptFocus::Ok);
}

#[test]
fn stage19_pdf_engine_invalid_request_keeps_server_renderer() {
    let mut a = test_app();
    let before = a.local_state().pdf_engine;
    a.apply(Cmd::SetPdfEngine { engine: "invalid".into() });
    assert_eq!(a.local_state().pdf_engine, before);
    assert!(a.local_state().message.contains("Неизвестный PDF-движок"));
    assert!(a.session.dirty);
}

#[test]
fn ppt_launch_focus_failure_keeps_visible_show_for_manual_restore() {
    let mut a = test_app();
    stage8_ppt(&mut a, 7);
    mark_controller_selected_for_fullscreen(&mut a);
    let now = Instant::now();
    if let ShowKind::Ppt(p) = &mut a.session.show.as_mut().unwrap().kind {
        p.phase = PptPhase::ActivatingFocus { since: now - FOCUS_TIMEOUT - Duration::from_millis(1), next: now };
        p.hwnd = 1;
    }
    let ctx = a.ctx.clone();
    a.tick_ppt(&ctx);
    assert!(a.session.show.is_some(), "видимый показ не выбрасываем на фон из-за неподтверждённого фокуса");
    assert!(matches!(stage8_ppt_info(&a).phase, PptPhase::Shown));
    assert!(matches!(a.ppt.focus, PptFocus::RestoreFailed { .. }));
}

#[test]
fn manual_focus_restore_after_timeout_does_not_queue_com_commands() {
    let mut a = test_app();
    stage8_ppt(&mut a, 7);
    mark_controller_selected_for_fullscreen(&mut a);
    if let ShowKind::Ppt(p) = &mut a.session.show.as_mut().unwrap().kind {
        p.hwnd = 123;
        p.phase = PptPhase::Shown;
    }
    a.ppt.activation_in_flight = Some(21);
    let before = a.ppt.activate_seq;
    a.apply(Cmd::RestorePptFocus);
    assert_eq!(a.ppt.activate_seq, before, "новый COM-запрос не отправляется");
    assert_eq!(a.ppt.activation_in_flight, Some(21));
    assert!(a.ui.status.contains("ещё выполняет"));
    assert!(matches!(stage8_ppt_info(&a).phase, PptPhase::Shown), "Win32 fallback не запускается");
}

#[test]
fn manual_restore_is_available_after_late_completion() {
    let mut a = test_app();
    stage8_ppt(&mut a, 7);
    mark_controller_selected_for_fullscreen(&mut a);
    if let ShowKind::Ppt(p) = &mut a.session.show.as_mut().unwrap().kind {
        p.hwnd = 123;
        p.phase = PptPhase::Shown;
    }
    a.ppt.activation_in_flight = Some(22);
    let gen = a.session.show_gen;
    stage8_out(&mut a, Out::Ppt {
        gen,
        ev: ppt::PptEvent::ActivateCompleted { request_id: 22, result: Ok(()) },
    });
    assert_eq!(a.ppt.activation_in_flight, None);
    let before = a.ppt.activate_seq;
    a.apply(Cmd::RestorePptFocus);
    assert_eq!(a.ppt.activate_seq, before + 1, "после завершения ручное восстановление снова доступно");
}

#[test]
fn manual_focus_restore_does_not_accumulate_com_requests() {
    let mut a = test_app();
    stage8_ppt(&mut a, 7);
    mark_controller_selected_for_fullscreen(&mut a);
    if let ShowKind::Ppt(p) = &mut a.session.show.as_mut().unwrap().kind {
        p.hwnd = 123;
        p.phase = PptPhase::Shown;
    }
    a.apply(Cmd::RestorePptFocus);
    // В тестовом Host нет канала: запрос не ушёл, координатор перешёл к Win32 fallback.
    assert_eq!(a.ppt.activate_seq, 1);
    assert!(matches!(stage8_ppt_info(&a).phase, PptPhase::ActivatingFocus { .. }));
    a.apply(Cmd::RestorePptFocus);
    assert_eq!(a.ppt.activate_seq, 1, "второй запрос не встаёт в очередь");
    assert!(a.ui.status.contains("уже выполняется"));
}

#[test]
fn restore_reveal_uses_sequential_activation_not_immediate_shown() {
    let mut a = test_app();
    stage8_ppt(&mut a, 7);
    if let ShowKind::Ppt(p) = &mut a.session.show.as_mut().unwrap().kind {
        p.hwnd = 123;
        p.phase = PptPhase::RestoreReveal(Instant::now());
    }
    let ctx = a.ctx.clone();
    a.tick_ppt(&ctx);
    assert!(
        matches!(stage8_ppt_info(&a).phase, PptPhase::ActivatingFocus { .. }),
        "возврат из увеличения идёт через подтверждаемую активацию"
    );
    assert!(!matches!(stage8_ppt_info(&a).phase, PptPhase::Shown));
}

#[test]
fn armed_fullscreen_video_is_eligible_for_focus_restore() {
    let mut a = test_app();
    stage8_video(&mut a, 1000);
    let gen = a.session.show_gen;
    a.stage.visible = true;
    mark_controller_selected_for_fullscreen(&mut a);
    assert!(!a.show_auto_focus_eligible(), "загрузка ещё не готова принимать Play");
    stage8_out(&mut a, Out::Video { gen, ev: video::VideoEvent::Ready(30.0) });
    assert_eq!(a.local_state().video.unwrap().state, VideoState::Armed);
    assert!(a.show_auto_focus_eligible(), "подготовленное видео должно получить клавиатурную цель до Space");
}

#[test]
fn fullscreen_lost_after_confirmation_starts_auto_restore() {
    let mut a = test_app();
    open_pdf(&mut a, 1001, 3);
    mark_controller_selected_for_fullscreen(&mut a);
    a.ppt.auto_foreground_override = Some(false);
    let t0 = Instant::now();
    a.handle_focus_probe(ppt::FocusProbe::Focused, t0, 0, true);
    assert_eq!(a.ppt.focus, PptFocus::Ok);
    a.handle_focus_probe(ppt::FocusProbe::Away { hwnd: 123, title: "Office".into() }, t0, 0, true);
    assert_eq!(a.ppt.focus, PptFocus::Ok, "одного замера недостаточно");
    assert_eq!(a.ppt.auto_attempts, 0);
    a.handle_focus_probe(
        ppt::FocusProbe::Away { hwnd: 123, title: "Office".into() },
        t0 + Duration::from_millis(350),
        0,
        true,
    );
    assert_eq!(a.ppt.auto_attempts, 1, "устойчивый Lost запускает восстановление");
    assert!(a.ppt.focus_restore_deadline.is_some());
    assert!(matches!(a.ppt.focus, PptFocus::Restoring { .. }));
}

#[test]
fn windowed_focus_loss_does_not_auto_restore() {
    let mut a = test_app();
    open_pdf(&mut a, 1002, 3);
    a.cfg.windowed = true;
    a.ppt.auto_foreground_override = Some(false);
    let t0 = Instant::now();
    a.handle_focus_probe(ppt::FocusProbe::Focused, t0, 0, true);
    a.handle_focus_probe(ppt::FocusProbe::Away { hwnd: 123, title: "Office".into() }, t0, 0, true);
    a.handle_focus_probe(
        ppt::FocusProbe::Away { hwnd: 123, title: "Office".into() },
        t0 + Duration::from_millis(350),
        0,
        true,
    );
    assert_eq!(a.ppt.focus, PptFocus::Lost { window: "Office".into() });
    assert_eq!(a.ppt.auto_attempts, 0);
    assert!(a.ppt.focus_restore_deadline.is_none());
    assert_eq!(a.ppt.auto_defer, Some("windowed"));
}

#[test]
fn unknown_focus_does_not_start_auto_restore() {
    let mut a = test_app();
    open_pdf(&mut a, 1004, 3);
    a.cfg.windowed = false;
    a.ppt.auto_foreground_override = Some(false);
    a.handle_focus_probe(ppt::FocusProbe::Focused, Instant::now(), 0, true);
    a.handle_focus_probe(ppt::FocusProbe::Unknown, Instant::now(), 0, true);
    assert_eq!(a.ppt.focus, PptFocus::Unknown);
    assert_eq!(a.ppt.auto_attempts, 0);
}

#[test]
fn com_busy_blocks_auto_restore_and_keeps_operation_id() {
    let mut a = test_app();
    stage8_ppt(&mut a, 7);
    if let ShowKind::Ppt(p) = &mut a.session.show.as_mut().unwrap().kind {
        p.hwnd = 123;
        p.phase = PptPhase::Shown;
    }
    mark_controller_selected_for_fullscreen(&mut a);
    a.ppt.focus = PptFocus::Lost { window: "Office".into() };
    a.ppt.activation_in_flight = Some(55);
    let seq = a.ppt.activate_seq;
    a.maybe_auto_restore_with(Instant::now(), "Office", false);
    assert_eq!(a.ppt.activation_in_flight, Some(55), "идентификатор не перезаписан");
    assert_eq!(a.ppt.activate_seq, seq, "второй COM-запрос не отправлен");
    assert_eq!(a.ppt.auto_defer, Some("com_busy"));
    assert!(!matches!(a.ppt.focus, PptFocus::Restoring { .. }));
}

#[test]
fn auto_restore_does_not_bypass_com_busy_on_restore_reveal() {
    let mut a = test_app();
    stage8_ppt(&mut a, 7);
    if let ShowKind::Ppt(p) = &mut a.session.show.as_mut().unwrap().kind {
        p.hwnd = 123;
        p.phase = PptPhase::RestoreReveal(Instant::now());
    }
    a.ppt.activation_in_flight = Some(56);
    let seq = a.ppt.activate_seq;
    let ctx = a.ctx.clone();
    a.tick_ppt(&ctx);
    assert!(
        matches!(stage8_ppt_info(&a).phase, PptPhase::Shown),
        "при занятом COM возврат из увеличения не зависает в ожидании"
    );
    assert_eq!(a.ppt.activation_in_flight, Some(56));
    assert_eq!(a.ppt.activate_seq, seq);
}

#[test]
fn auto_restore_attempts_are_bounded() {
    let mut a = test_app();
    open_pdf(&mut a, 1005, 3);
    mark_controller_selected_for_fullscreen(&mut a);
    a.ppt.focus = PptFocus::Lost { window: "Office".into() };
    a.ppt.auto_attempts = AUTO_RESTORE_MAX;
    a.maybe_auto_restore_with(Instant::now(), "Office", false);
    assert!(matches!(a.ppt.focus, PptFocus::RestoreFailed { .. }));
    assert!(a.ppt.focus_restore_deadline.is_none(), "новых попыток нет");
    assert_eq!(a.ppt.auto_attempts, AUTO_RESTORE_MAX);
}

#[test]
fn repeated_probe_during_auto_restore_does_not_duplicate_requests() {
    let mut a = test_app();
    open_pdf(&mut a, 1006, 3);
    mark_controller_selected_for_fullscreen(&mut a);
    a.ppt.focus = PptFocus::Lost { window: "Office".into() };
    let now = Instant::now();
    a.maybe_auto_restore_with(now, "Office", false);
    assert_eq!(a.ppt.auto_attempts, 1);
    for _ in 0..3 {
        a.maybe_auto_restore_with(now, "Office", false);
    }
    assert_eq!(a.ppt.auto_attempts, 1, "повторные тики не шлют новые запросы");
    assert!(a.ppt.focus_restore_deadline.is_some());
}

#[test]
fn paused_or_zoomed_show_does_not_auto_restore() {
    let mut a = test_app();
    open_pdf(&mut a, 1009, 3);
    mark_controller_selected_for_fullscreen(&mut a);
    a.ppt.focus = PptFocus::Lost { window: "Office".into() };
    a.stage.auto_focus_paused = true;
    a.maybe_auto_restore_with(Instant::now(), "Office", false);
    assert_eq!(a.ppt.auto_attempts, 0);
    assert_eq!(a.ppt.auto_defer, Some("not_shown"));
    a.stage.auto_focus_paused = false;
    a.session.show.as_mut().unwrap().zoom = 2.0;
    a.maybe_auto_restore_with(Instant::now(), "Office", false);
    assert_eq!(a.ppt.auto_attempts, 0, "во время увеличения авто-восстановление выключено");
}

#[test]
fn stage51_independent_local_pdf_is_not_captured_by_remote_group() {
    let mut a = test_app();
    a.show_control.start(1, stage51_group_file(), vec![stage51_remote_seed()]);
    open_pdf(&mut a, 21, 5);
    a.act(Cmd::GoTo { page: 2 });
    assert_eq!(a.session.show.as_ref().unwrap().page, 2, "локальный PDF получил команду");
    assert_eq!(a.show_control.active().unwrap().target_slide, 1, "группа не перехватила GoTo");
}

#[test]
fn stage51_independent_local_video_is_not_captured_by_remote_group() {
    let mut a = test_app();
    a.show_control.start(1, stage51_group_file(), vec![stage51_remote_seed()]);
    stage8_video(&mut a, 22);
    a.act(Cmd::GoTo { page: 3 });
    assert!(a.session.show.is_some());
    assert_eq!(a.show_control.active().unwrap().target_slide, 1, "видео не управляет группой");
}

#[test]
fn stage51_independent_local_powerpoint_is_not_captured_by_remote_group() {
    let mut a = test_app();
    a.show_control.start(1, stage51_group_file(), vec![stage51_remote_seed()]);
    stage8_ppt(&mut a, 23);
    a.act(Cmd::Next);
    assert_eq!(a.show_control.active().unwrap().target_slide, 1, "локальный PPTX не управляет группой");
    a.act(Cmd::Prev);
    assert_eq!(a.show_control.active().unwrap().target_slide, 1);
}

#[test]
fn stage51_local_close_does_not_close_remote_group() {
    let mut a = test_app();
    a.show_control.start(1, stage51_group_file(), vec![stage51_remote_seed()]);
    open_pdf(&mut a, 25, 5);
    a.act(Cmd::Close);
    assert!(a.session.show.is_none());
    assert!(a.show_control.active().is_some());
    assert!(!a.show_control.active().unwrap().closing);
}

#[test]
fn stage51_plain_local_mode_without_fleet_still_navigates() {
    let mut a = test_app();
    open_pdf(&mut a, 27, 5);
    a.act(Cmd::GoTo { page: 3 });
    assert_eq!(a.session.show.as_ref().unwrap().page, 3);
    a.act(Cmd::Close);
    assert!(a.session.show.is_none());
}

#[test]
fn remote_group_navigation_updates_target_without_local_slideshow() {
    let mut a = test_app();
    a.show_control.start(
        1,
        stage51_group_file(),
        vec![show_coordinator::ParticipantSeed {
            agent_id: "agent-a".into(),
            session_id: 1,
            show_id: 77,
            slide_sync: true,
            chairman_control: false,
            raster_show: false,
            chairman_ack: false,
        }],
    );
    let mut status = fleet::protocol::PresentationStatus::idle();
    status.session_id = 1;
    status.show_id = 77;
    status.phase = fleet::protocol::PresentationPhase::Shown;
    status.file = Some(stage51_group_file());
    status.current_slide = Some(1);
    status.total_slides = Some(10);
    a.show_control.on_status("agent-a", &status, Instant::now());
    a.show_next();
    let active = a.show_control.active().unwrap();
    assert_eq!(active.target_slide.index(), Some(2));
    assert_eq!(
        active.participants["agent-a"]
            .pending
            .as_ref()
            .map(|pending| pending.target_slide),
        Some(2),
        "удалённый Agent получает цель без локального GotoCompleted"
    );
    assert!(a.session.show.is_none(), "Controller не открывает локальный показ");
}
