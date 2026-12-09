//! Stage 4: tests of the real App command dispatcher, with no PowerPoint or real files.
//! PDF entries are synthetic; no GUI window, external server or PowerPoint is used.
//! Production command logging may still append to the usual application log.
use super::*;

use crate::test_support::test_app;

fn pdf_item(id: u64, pages: usize) -> Item {
    Item {
        id, name: format!("deck_{id}.pdf"), kind: "PDF".into(),
        src: PathBuf::from(format!("not_created_{id}.pdf")),
        pdf: Some(PathBuf::from(format!("not_created_{id}.pdf"))),
        pages, status: Status::Ready, slides: None, repeat: false, linked: vec![],
    }
}

fn open_pdf(app: &mut App, id: u64, pages: usize) {
    app.session.items.push(pdf_item(id, pages));
    app.apply(Cmd::Open { id });
    assert_eq!(app.session.show.as_ref().map(|s| s.id), Some(id));
}

// Stage 5: the stage Esc state machine is exercised without creating an OS window.

// Stage 6: network controller, failover-resume and safe stage state-machine tests.
// These reuse the synthetic App; no server, client socket, Office or stage window is started.
fn saved_server(name: &str, ip: &str, port: &str, password: &str) -> SavedServer {
    SavedServer {
        name: name.into(), ip: ip.into(), port: port.into(), password: password.into(),
    }
}

fn mock_connected_client() -> (App, tokio::sync::mpsc::UnboundedReceiver<CliReq>) {
    let mut a = test_app();
    let (client, rx) = net::mock_client_for_tests();
    a.net.client = Some(client);
    a.net.connected = true;
    (a, rx)
}

fn resume(name: &str, page: usize, opened: Option<u64>) -> Resume {
    Resume { name: name.into(), page, opened, since: Instant::now() }
}

fn healthy_snapshot() -> health::HealthInfo {
    health::HealthInfo {
        ui_ok: true,
        disk_free_mb: 32_000,
        disk_total_mb: 64_000,
        monitors: vec!["1920x1080".into()],
        monitors_max: 1,
        ..Default::default()
    }
}

// Stage 7: headless egui state/interaction coverage. Rendering the operator panels here
// never opens a native viewport, starts a server or launches PowerPoint/media engines.
// Each test uses the same synthetic App established by test_app().
fn stage7_frame(app: &mut App, mut draw: impl FnMut(&mut App, &mut egui::Ui, &StateMsg)) {
    let ctx = app.ctx.clone();
    configure_operator_style(&ctx);
    let state = app.view();
    let mut input = egui::RawInput::default();
    input.screen_rect = Some(egui::Rect::from_min_size(
        egui::Pos2::ZERO, egui::vec2(1400.0, 950.0),
    ));
    let _ = ctx.run(input, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            draw(app, ui, &state);
        });
    });
}

fn stage7_media(id: i32, state: u8, video: bool) -> MediaInfo {
    MediaInfo {
        id, name: format!("Медиа {id}"), video, state, pos: 12, dur: 125,
        rect: [0.15, 0.2, 0.7, 0.85],
    }
}

fn stage7_remote_pdf(page: usize, pages: usize) -> StateMsg {
    StateMsg {
        active: Some(10), page, pages,
        zoom: 1.0, view: [0.0, 0.0, 1.0, 1.0],
        items: vec![ItemInfo {
            id: 10, name: "Презентация.pdf".into(), kind: "PDF".into(),
            pages, ready: true, ..Default::default()
        }],
        ..Default::default()
    }
}

fn stage7_key_commands(view: &StateMsg, keys: &[egui::Key], modifiers: egui::Modifiers) -> Vec<Cmd> {
    let ctx = egui::Context::default();
    let mut raw = egui::RawInput::default();
    raw.modifiers = modifiers;
    raw.events = keys.iter().map(|&key| egui::Event::Key {
        key, physical_key: None, pressed: true, repeat: false, modifiers,
    }).collect();
    let mut cmds = Vec::new();
    let _ = ctx.run(raw, |ctx| cmds = nav_keys(ctx, view, false));
    cmds
}

fn press_presentation_arrow(app: &mut App, key: egui::Key) -> bool {
    let ctx = egui::Context::default();
    let mut raw = egui::RawInput::default();
    raw.events = vec![egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE
    }];
    let mut handled = false;
    let _ = ctx.run(raw, |ctx| handled = app.handle_presentation_arrows(ctx));
    handled
}

// Stage 8: drive the real event dispatcher with synthetic, in-memory events.
// No COM bridge, audio device, native window, video decoding, or network port.
fn stage8_ppt(app: &mut App, id: u64) {
    app.session.items.push(Item { kind: "PPTX".into(), pdf: None, slides: None, ..pdf_item(id, 6) });
    app.session.show_gen += 1;
    app.session.show = Some(Show {
        id, page: 0, pages: 6, gen: app.session.show_gen,
        kind: ShowKind::Ppt(PptShow {
            phase: PptPhase::PreparingPowerPoint, hwnd: 0, zoom_img: None,
            zoom_busy: None, zoom_up: false, media: (0, vec![]),
        }),
        opened: Instant::now(), zoom: 1.0, center: (0.5, 0.5),
    });
}

fn stage8_video(app: &mut App, id: u64) {
    app.session.show_gen += 1;
    app.session.show = Some(Show {
        id, page: 0, pages: 1, gen: app.session.show_gen,
        kind: ShowKind::Video(VideoShow {
            player: video::mock_for_tests(),
            hwnd: None,
            state: VideoState::Loading,
            phase: crate::fleet::protocol::VideoPhase::Preparing,
            pos: 0.0,
            dur: 0.0,
            muted_desired: false,
            muted_confirmed: None,
            mute_error: None,
            playback_error: None,
        }),
        opened: Instant::now(), zoom: 1.0, center: (0.5, 0.5),
    });
}

fn stage8_img() -> egui::ColorImage {
    egui::ColorImage::from_rgba_unmultiplied([2, 2], &[
        255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
    ])
}

fn stage8_out(app: &mut App, msg: Out) {
    app.bus.tx.send(msg).unwrap();
    let ctx = app.ctx.clone();
    app.poll(&ctx);
}

fn stage8_client(app: &mut App, ev: CliEvent) {
    app.net.cli_tx.send(ev).unwrap();
    let ctx = app.ctx.clone();
    app.poll(&ctx);
}

fn stage8_server(app: &mut App, ev: SrvEvent) {
    app.net.srv_tx.send(ev).unwrap();
    let ctx = app.ctx.clone();
    app.poll(&ctx);
}

fn stage8_ppt_info(app: &App) -> &PptShow {
    match &app.session.show.as_ref().unwrap().kind {
        ShowKind::Ppt(p) => p,
        _ => panic!("expected PPT show"),
    }
}

struct Stage8Scratch(PathBuf);
impl Stage8Scratch {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!("presentator_stage8_state_{}", net::unique_prefix()));
        std::fs::create_dir_all(&p).unwrap();
        Self(p)
    }
    fn path(&self, file: &str) -> PathBuf { self.0.join(file) }
}
impl Drop for Stage8Scratch {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

/// FIX-04: список — только восстановление, никакой уборки чужого рабочего каталога.
fn list_controller(work: &Path, port: &str) -> App {
    let mut a = test_app();
    a.work_dir = work.to_path_buf();
    a.cfg.port = port.into();
    a
}

// Stage 9: exercise the real scene-building path with an egui context in memory.
// In windowed mode these tests do not move an OS window or contact PowerPoint.
fn stage9_scene_frame(a: &mut App) {
    a.stage.visible = true;
    a.stage.bg_checked = true; // no disk access or asynchronous background loading
    a.cfg.windowed = true;
    let ctx = a.ctx.clone();
    ctx.set_embed_viewports(true); // the stage is rendered inside the test frame
    let mut input = egui::RawInput::default();
    input.screen_rect = Some(egui::Rect::from_min_size(
        egui::Pos2::ZERO, egui::vec2(1280.0, 720.0),
    ));
    let _ = ctx.run(input, |ctx| a.stage_window(ctx));
}

fn stage20_text_rects(shape: &egui::epaint::Shape, out: &mut Vec<(String, egui::Rect)>) {
    match shape {
        egui::epaint::Shape::Text(text) => out.push((
            text.galley.job.text.clone(),
            egui::Rect::from_min_size(text.pos, text.galley.size()),
        )),
        egui::epaint::Shape::Vec(shapes) => {
            for shape in shapes { stage20_text_rects(shape, out); }
        }
        _ => {}
    }
}

// Редизайн: проверяем настоящую отрисовку egui без создания окон Windows.

// ---------------------------------------------------------------- PptLaunch

// ------------------------------------------------ подтверждаемая COM-активация

fn com_waiting(app: &mut App, request_id: u64) {
    stage8_ppt(app, 7);
    if let ShowKind::Ppt(p) = &mut app.session.show.as_mut().unwrap().kind {
        p.hwnd = 123;
        p.phase = PptPhase::WaitingComActivation { request_id, since: Instant::now() };
    }
}

// ------------------------------------------------ FIX-03/FIX-04: фокус

fn mark_controller_selected_for_fullscreen(app: &mut App) {
    app.cfg.windowed = false;
    app.show_service.transitional_mut().start(
        9000,
        fleet::protocol::FileMeta {
            sha256: "e".repeat(64),
            size: 1,
            name: "focus-test.pptx".into(),
        },
        vec![show_coordinator::ParticipantSeed {
            agent_id: show_coordinator::LOCAL_TARGET.into(),
            session_id: 0,
            show_id: 9001,
            slide_sync: true,
            chairman_control: false,
            raster_show: false,
            chairman_ack: false,
        }],
    );
}

// Stage 5.1: маршрутизация локального показа и группы, Home/End и проверяемый
// локальный переход. Без реального PowerPoint, окна и сети.
fn stage51_group_file() -> fleet::protocol::FileMeta {
    fleet::protocol::FileMeta { sha256: "a".repeat(64), size: 1, name: "deck.pptx".into() }
}

fn stage51_remote_seed() -> show_coordinator::ParticipantSeed {
    show_coordinator::ParticipantSeed {
        agent_id: "agent-a".into(),
        session_id: 7,
        show_id: 10,
        slide_sync: true,
        chairman_control: false, raster_show: false, chairman_ack: false,
    }
}

fn stage51_local_seed(show_id: u64) -> show_coordinator::ParticipantSeed {
    show_coordinator::ParticipantSeed {
        agent_id: show_coordinator::LOCAL_TARGET.into(),
        session_id: 0,
        show_id,
        slide_sync: true,
        chairman_control: false, raster_show: false, chairman_ack: false,
    }
}

fn stage51_group_shown(app: &mut App, total: u32) {
    let mut status = fleet::protocol::PresentationStatus::idle();
    status.session_id = 7;
    status.show_id = 10;
    status.phase = fleet::protocol::PresentationPhase::Shown;
    status.current_slide = Some(1);
    status.total_slides = Some(total);
    status.state_seq = 1;
    status.file = Some(stage51_group_file());
    app.show_service.transitional_mut().on_status("agent-a", &status, Instant::now());
}

mod application;
mod audio;
mod commands;
mod storage;
mod navigation;
mod powerpoint;
mod scene;
mod video_commands;
