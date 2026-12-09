use super::*;

#[test]
fn command_video_repeat_changes_only_named_item() {
    let mut a = test_app();
    a.session.items.push(pdf_item(4, 1));
    a.session.items.push(pdf_item(5, 1));
    a.apply(Cmd::VideoRepeat { id: 5, on: true });
    assert!(!a.session.items[0].repeat);
    assert!(a.session.items[1].repeat);
    a.apply(Cmd::VideoRepeat { id: 999, on: true });
    assert!(!a.session.items[0].repeat);
}

#[test]
fn stage_double_escape_closes_video_in_all_states() {
    for state in [VideoState::Loading, VideoState::Armed, VideoState::Playing, VideoState::Paused] {
        let mut a = test_app();
        stage8_video(&mut a, 901);
        a.stage.visible = true;
        if let Some(ShowKind::Video(v)) = a.session.show.as_mut().map(|s| &mut s.kind) {
            v.state = state;
        }
        a.esc_press();
        assert!(a.session.show.is_some(), "одиночный Esc не закрывает видео");
        a.esc_press();
        assert!(a.session.show.is_none(), "двойной Esc закрывает видео в состоянии {state:?}");
        assert!(a.stage.visible);
    }
}

#[test]
fn ui_video_label_covers_all_playback_states() {
    for (state, prefix, color) in [
        (VideoState::Loading, "видео загружается", GRAY),
        (VideoState::Armed, "готово к запуску", GREEN),
        (VideoState::Playing, "▶ 01:01 / 02:05", GREEN),
        (VideoState::Paused, "пауза 01:01 / 02:05", BLUE),
    ] {
        let (label, actual) = video_label(&VideoInfo { state, pos: 61, dur: 125 });
        assert!(label.starts_with(prefix), "{label:?}");
        assert_eq!(actual, color);
    }
}

#[test]
fn ui_goto_typed_refuses_video_and_inactive_presentations() {
    let mut a = test_app();
    let view = stage7_remote_pdf(0, 10);
    assert!(!a.goto_typed("12", false, &view));
    assert_eq!(a.ui.goto_buf, "12");
    let mut video = view.clone();
    video.video = Some(VideoInfo { state: VideoState::Armed, pos: 0, dur: 0 });
    assert!(!a.goto_typed("3", false, &video));
    assert!(a.ui.goto_buf.is_empty());
    let mut inactive = view;
    inactive.active = None;
    assert!(!a.goto_typed("2", true, &inactive));
    assert!(a.ui.goto_buf.is_empty());
}

#[test]
fn local_image_and_standalone_video_do_not_offer_arrows() {
    let mut app = test_app();
    stage8_video(&mut app, 36);
    app.session.items.push(Item { kind: "видео".into(), ..pdf_item(36, 1) });
    let video = app.preview_navigation_availability(&app.local_state());
    assert_eq!(
        (video.prev, video.next),
        (false, false),
        "отдельное видео использует видеопульт, а не стрелки"
    );

    app.session.items.push(Item { kind: KIND_IMAGE.into(), ..pdf_item(37, 1) });
    app.session.show_gen += 1;
    app.session.show = Some(Show {
        id: 37,
        page: 0,
        pages: 1,
        gen: app.session.show_gen,
        kind: ShowKind::Image(None),
        opened: Instant::now(),
        zoom: 1.0,
        center: (0.5, 0.5)
    });
    let image = app.preview_navigation_availability(&app.local_state());
    assert_eq!(
        (image.prev, image.next),
        (false, false),
        "изображению стрелки не нужны"
    );
}

#[test]
fn stage84_local_video_window_owns_stage_until_confirmed_close() {
    let mut a = test_app();
    stage8_video(&mut a, 8401);
    let gen = a.session.show_gen;
    stage8_out(&mut a, Out::Video { gen, ev: video::VideoEvent::Window(101) });
    for state in [VideoState::Loading, VideoState::Armed, VideoState::Playing, VideoState::Paused] {
        if let ShowKind::Video(video) = &mut a.session.show.as_mut().unwrap().kind {
            video.state = state;
        }
        assert!(
            !a.session.show.as_ref().unwrap().stage_on_top_with(|_| true),
            "видео выше фона в состоянии {state:?}"
        );
    }
    assert!(
        a.session.show.as_ref().unwrap().stage_on_top_with(|_| false),
        "недействительный HWND не блокирует возврат фона"
    );
    stage8_out(&mut a, Out::Video { gen: gen + 1, ev: video::VideoEvent::Window(999) });
    assert_eq!(a.session.show.as_ref().unwrap().video().unwrap().hwnd, Some(101));
    stage8_out(&mut a, Out::Video { gen, ev: video::VideoEvent::Ended });
    assert_eq!(a.session.show.as_ref().unwrap().video().unwrap().hwnd, Some(101));
    stage8_out(&mut a, Out::Video { gen, ev: video::VideoEvent::Stopped });
    assert_eq!(a.session.show.as_ref().unwrap().video().unwrap().hwnd, Some(101));

    a.close_show();
    assert!(a.session.show.is_none());
    assert_eq!(a.local_video_closing.len(), 1);
    assert_eq!(a.local_video_closing[0].0, gen);
    assert_eq!(a.local_video_closing[0].1, Some(101));
    stage8_out(&mut a, Out::Video { gen, ev: video::VideoEvent::Closed });
    assert!(a.local_video_closing.is_empty(), "Closed возвращает фон");
}

#[test]
fn stage8_video_ready_transitions_to_armed() {
    let mut a = test_app(); stage8_video(&mut a, 22);
    let gen = a.session.show_gen;
    stage8_out(&mut a, Out::Video { gen, ev: video::VideoEvent::Ready(85.0) });
    let v = a.local_state().video.unwrap();
    assert_eq!(v.state, VideoState::Armed);
    assert_eq!(v.dur, 85);
}

#[test]
fn stage8_video_playing_and_paused_follow_position_events() {
    let mut a = test_app(); stage8_video(&mut a, 22);
    let gen = a.session.show_gen;
    a.apply(Cmd::Play); // loading: ignored
    stage8_out(&mut a, Out::Video { gen, ev: video::VideoEvent::Ready(100.0) });
    a.apply(Cmd::Play); // armed: starts playback without a native player
    stage8_out(&mut a, Out::Video { gen, ev: video::VideoEvent::Pos { pos: 25.5, dur: 100.0, playing: false } });
    assert_eq!(a.local_state().video.unwrap().state, VideoState::Paused);
    stage8_out(&mut a, Out::Video { gen, ev: video::VideoEvent::Pos { pos: 26.0, dur: 100.0, playing: true } });
    let v = a.local_state().video.unwrap();
    assert_eq!(v.state, VideoState::Playing);
    assert_eq!(v.pos, 26);
}

#[test]
fn stage642_video_status_distinguishes_ready_stopped_and_ended() {
    let mut a = test_app();
    stage8_video(&mut a, 22);
    let gen = a.session.show_gen;
    stage8_out(&mut a, Out::Video { gen, ev: video::VideoEvent::Ready(30.0) });
    let phase = |a: &App| match &a.session.show.as_ref().unwrap().kind {
        ShowKind::Video(v) => v.phase,
        _ => panic!("Video expected"),
    };
    assert_eq!(phase(&a), fleet::protocol::VideoPhase::Ready);
    stage8_out(&mut a, Out::Video { gen, ev: video::VideoEvent::Stopped });
    assert_eq!(phase(&a), fleet::protocol::VideoPhase::Stopped);
    assert_eq!(a.session.show.as_ref().unwrap().video().unwrap().state, VideoState::Armed);
    stage8_out(&mut a, Out::Video { gen, ev: video::VideoEvent::Ended });
    assert_eq!(phase(&a), fleet::protocol::VideoPhase::Ended);
    let v = a.session.show.as_ref().unwrap().video().unwrap();
    assert_eq!(v.pos, 0.0);
    assert_eq!(v.state, VideoState::Armed, "Classic по-прежнему Armed после Ended");
}

#[test]
fn stage642_local_video_mute_event_is_kept_for_group_status() {
    let mut a = test_app();
    stage8_video(&mut a, 22);
    let gen = a.session.show_gen;
    stage8_out(&mut a, Out::Video {
        gen,
        ev: video::VideoEvent::Mute {
            desired: true,
            confirmed: Some(true),
            error: None,
        },
    });
    let v = a.session.show.as_ref().unwrap().video().unwrap();
    assert!(v.muted_desired);
    assert_eq!(v.muted_confirmed, Some(true));
    assert!(a.session.dirty);
}

#[test]
fn stage8_video_end_arms_again_without_closing_file() {
    let mut a = test_app(); stage8_video(&mut a, 22);
    let gen = a.session.show_gen;
    stage8_out(&mut a, Out::Video { gen, ev: video::VideoEvent::Ready(30.0) });
    a.apply(Cmd::Play);
    stage8_out(&mut a, Out::Video { gen, ev: video::VideoEvent::Ended });
    let v = a.local_state().video.unwrap();
    assert_eq!(v.state, VideoState::Armed);
    assert_eq!(v.pos, 0);
    assert!(a.ui.status.contains("готово"));
    assert!(a.session.show.is_some());
}

#[test]
fn stage8_video_error_closes_only_current_generation() {
    let mut a = test_app(); stage8_video(&mut a, 22);
    let gen = a.session.show_gen;
    stage8_out(&mut a, Out::Video { gen: gen + 1, ev: video::VideoEvent::Error("stale".into()) });
    assert!(a.session.show.is_some());
    stage8_out(&mut a, Out::Video { gen, ev: video::VideoEvent::Error("decoder failed".into()) });
    assert!(a.session.show.is_none());
    assert!(a.ui.status.contains("decoder failed"));
}

#[test]
fn stage8_video_events_do_not_turn_pdf_into_video() {
    let mut a = test_app(); open_pdf(&mut a, 22, 4);
    let gen = a.session.show_gen;
    stage8_out(&mut a, Out::Video { gen, ev: video::VideoEvent::Ready(100.0) });
    assert!(a.local_state().video.is_none());
    assert_eq!(a.local_state().pages, 4);
}

#[test]
fn stage8_video_navigation_commands_keep_video_item_open() {
    let mut a = test_app(); stage8_video(&mut a, 41);
    let id = a.session.show.as_ref().unwrap().id;
    for cmd in [Cmd::Next, Cmd::Prev, Cmd::GoTo { page: 0 }, Cmd::GoTo { page: 99 }] {
        a.apply(cmd);
        assert_eq!(a.session.show.as_ref().unwrap().id, id);
    }
}

#[test]
fn stage8_video_transport_toggles_armed_playing_and_paused() {
    let mut a = test_app(); stage8_video(&mut a, 41);
    let gen = a.session.show_gen;
    stage8_out(&mut a, Out::Video { gen, ev: video::VideoEvent::Ready(50.0) });
    a.apply(Cmd::Play);
    assert_eq!(a.local_state().video.unwrap().state, VideoState::Playing);
    a.apply(Cmd::Play);
    assert_eq!(a.local_state().video.unwrap().state, VideoState::Paused);
    a.apply(Cmd::Play);
    assert_eq!(a.local_state().video.unwrap().state, VideoState::Playing);
}

#[test]
fn stage9_scene_video_armed_does_not_start_native_decoder() {
    let mut a = test_app();
    stage8_video(&mut a, 910);
    let gen = a.session.show_gen;
    stage8_out(&mut a, Out::Video { gen, ev: video::VideoEvent::Ready(100.0) });
    stage9_scene_frame(&mut a);
    assert_eq!(a.local_state().video.unwrap().state, VideoState::Armed);
}

#[test]
fn stage20_video_status_never_overlaps_controls_at_narrow_widths() {
    for width in [520.0, 750.0, 1000.0] {
        for state in [VideoState::Loading, VideoState::Armed, VideoState::Playing, VideoState::Paused] {
            let mut app = test_app();
            let ctx = app.ctx.clone();
            configure_operator_style(&ctx);
            let mut view = stage7_remote_pdf(0, 1);
            view.video = Some(VideoInfo { state, pos: 61, dur: 125 });
            app.ui.status = "Длинное сообщение о состоянии сервера ".repeat(10);
            app.ui.selected = Some(10);
            let mut output = Vec::new();
            for _ in 0..3 {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 650.0))),
                    ..Default::default()
                };
                let frame = ctx.run(input, |ctx| {
                    egui::TopBottomPanel::bottom("stage20_bottom").show(ctx, |ui| {
                        app.bottom_bar(ui, &view);
                    });
                });
                output.clear();
                for shape in &frame.shapes { stage20_text_rects(&shape.shape, &mut output); }
            }
            let (_, status_rect) = output.iter().find(|(text, _)| text.starts_with("Видео · "))
                .expect("video status must remain visible");
            for label in ["◀ Назад", "Вперёд ▶", "▶ Показать", "■ Закрыть показ", "Удалить"] {
                let (_, button_rect) = output.iter().find(|(text, _)| text == label)
                    .expect("show control must remain visible");
                assert!(!status_rect.intersects(*button_rect), "overlap at width {width}: {label}");
                assert!(button_rect.left() >= 0.0 && button_rect.right() <= width + 1.0);
            }
        }
    }
}
