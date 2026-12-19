use super::*;
use crate::fleet::protocol::{
    AgentCapabilities, FileMeta, FleetCommand, PresentationCommand, PresentationPhase,
    PresentationStatus, SceneKind, SceneState, SceneTimer,
};

fn presentation_file(name: &str) -> FileMeta {
    FileMeta { sha256: "a".repeat(64), size: 100, name: name.into() }
}

fn start_presentation_agent(settings: AgentSettings, secret: &str) -> (AgentHandle, Receiver<AgentEvent>) {
    start_agent_with_platform(
        settings,
        secret,
        crate::fleet::agent::AgentPlatformInfo {
            capabilities: AgentCapabilities {
                remote_show: true,
                slide_sync: true,
                scene_control: true,
                ..AgentCapabilities::default()
            },
            ..crate::fleet::agent::AgentPlatformInfo::default()
        },
    )
}

fn targets(controller: &ControllerHandle, ids: &[&str]) -> Vec<(String, u64)> {
    let snapshot = controller.snapshot();
    ids.iter()
        .map(|id| {
            let session = snapshot.agents.get(*id).map_or(0, |a| a.session_id);
            ((*id).to_string(), session)
        })
        .collect()
}

fn wait_presentation_command(handle: &AgentHandle) -> (u64, PresentationCommand) {
    let end = Instant::now() + Duration::from_secs(5);
    while Instant::now() < end {
        let commands = handle.drain_presentation_commands();
        if let Some((session, _epoch, command)) = commands.into_iter().next() {
            return (session, command);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("команда показа не получена Agent");
}

fn wait_scene_command(handle: &AgentHandle) -> (u64, SceneState) {
    let end = Instant::now() + Duration::from_secs(5);
    while Instant::now() < end {
        if let Some(command) = handle.take_scene_command() {
            return command;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("команда сцены не получена Agent");
}

fn presentation_status(operation_id: u64, show_id: u64, phase: PresentationPhase, file: FileMeta) -> PresentationStatus {
    let mut status = PresentationStatus::idle();
    status.operation_id = operation_id;
    status.show_id = show_id;
    status.phase = phase;
    status.file = Some(file);
    status
}

#[test]
fn presentation_states_are_independent_and_diagnosis_works_during_start() {
    let (controller, _events, addr) = start_controller(0);
    let port = addr_port(&addr);
    let (agent_a, _events_a) = start_presentation_agent(agent_settings(port, "show-a", "Show A", false), SECRET);
    let (agent_b, _events_b) = start_presentation_agent(agent_settings(port, "show-b", "Show B", false), SECRET);
    wait_snapshot(&controller, 5.0, |s| s.agents.values().filter(|a| a.state == AgentConnectionState::Online).count() == 2)
        .expect("два Agent не подключились");
    controller.open_presentation(targets(&controller, &["show-a", "show-b"]), 71, 9, presentation_file("deck.pptx")).unwrap();
    let (session_a, command_a) = wait_presentation_command(&agent_a);
    let (session_b, command_b) = wait_presentation_command(&agent_b);
    assert!(session_a > 0 && session_b > 0);
    assert!(matches!(command_a, PresentationCommand::Open { operation_id: 71, show_id: 9, .. }));
    assert!(matches!(command_b, PresentationCommand::Open { operation_id: 71, show_id: 9, .. }));

    agent_a.publish_presentation(presentation_status(71, 9, PresentationPhase::Starting, presentation_file("deck.pptx")));
    agent_b.publish_presentation(presentation_status(71, 9, PresentationPhase::Shown, presentation_file("deck.pptx")));
    let snap = wait_snapshot(&controller, 5.0, |s| {
        s.presentations.get("show-a").is_some_and(|p| p.phase == PresentationPhase::Starting)
            && s.presentations.get("show-b").is_some_and(|p| p.phase == PresentationPhase::Shown)
    })
    .expect("независимые состояния не доставлены");
    assert_eq!(snap.presentations["show-a"].session_id, snap.agents["show-a"].session_id);
    assert!(snap.presentations["show-b"].confirmed);

    controller.send_command(vec!["show-a".into(), "show-b".into()], FleetCommand::Ping).unwrap();
    wait_snapshot(&controller, 5.0, |s| {
        s.results.get("show-a").is_some_and(|r| r.contains("pong"))
            && s.results.get("show-b").is_some_and(|r| r.contains("pong"))
    })
    .expect("диагностические команды не отвечают во время запуска");

    agent_a.publish_presentation(presentation_status(71, 9, PresentationPhase::Failed, presentation_file("deck.pptx")));
    wait_snapshot(&controller, 5.0, |s| {
        s.presentations.get("show-a").is_some_and(|p| p.phase == PresentationPhase::Failed)
            && s.presentations.get("show-b").is_some_and(|p| p.phase == PresentationPhase::Shown)
    })
    .expect("ошибка одного Agent повлияла на другой");
    controller.close_presentation(targets(&controller, &["show-a", "show-b"]), 72, 9).unwrap();
    assert!(matches!(wait_presentation_command(&agent_a).1, PresentationCommand::Close { operation_id: 72, show_id: 9 }));
    assert!(matches!(wait_presentation_command(&agent_b).1, PresentationCommand::Close { operation_id: 72, show_id: 9 }));
    agent_a.stop();
    agent_b.stop();
    controller.stop();
}

#[test]
fn reset_bypasses_saturated_agent_queue_and_targets_only_one_agent() {
    let (controller, _events, addr) = start_controller(0);
    let port = addr_port(&addr);
    let platform = || crate::fleet::agent::AgentPlatformInfo {
        capabilities: crate::fleet::protocol::AgentCapabilities {
            remote_show: true,
            emergency_reset: true,
            ..Default::default()
        },
        ..Default::default()
    };
    let (agent_a, _events_a) = start_agent_with_platform(
        agent_settings(port, "reset-a", "Reset A", false),
        SECRET,
        platform(),
    );
    let (agent_b, _events_b) = start_agent_with_platform(
        agent_settings(port, "reset-b", "Reset B", false),
        SECRET,
        platform(),
    );
    wait_snapshot(&controller, 5.0, |s| {
        ["reset-a", "reset-b"].iter().all(|id| {
            s.agents.get(*id).is_some_and(|agent| agent.state == AgentConnectionState::Online)
        })
    }).unwrap();
    let session_a = agent_a.current_session();
    controller
        .open_presentation(
            vec![("reset-a".into(), session_a)],
            50,
            1_099,
            presentation_file("deck.pptx"),
        )
        .unwrap();
    assert!(matches!(
        wait_presentation_command(&agent_a).1,
        PresentationCommand::Open { operation_id: 50, show_id: 1_099, .. }
    ));
    let mut rejected = false;
    for operation in 100..2_100 {
        if controller
            .open_presentation(
                vec![("reset-a".into(), session_a)],
                operation,
                operation + 1_000,
                presentation_file("deck.pptx"),
            )
            .is_err()
        {
            rejected = true;
            break;
        }
    }
    assert!(rejected, "обычная очередь должна достичь предела без удаления команд");
    controller
        .force_reset_presentation("reset-a".into(), session_a, 10_000, 1_100)
        .expect("Reset обгоняет заполненный ordinary input");
    let deadline = Instant::now() + Duration::from_secs(5);
    let reset = loop {
        let commands = agent_a.drain_force_reset_commands();
        if let Some((session, _epoch, command)) = commands.into_iter().next() {
            break (session, command);
        }
        assert!(Instant::now() < deadline, "Reset не достиг Agent priority queue");
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(reset.0, session_a);
    assert!(matches!(reset.1, PresentationCommand::ForceReset { operation_id: 10_000, show_id: 1_100 }));
    assert!(agent_b.drain_force_reset_commands().is_empty());
    agent_a.stop();
    agent_b.stop();
    controller.stop();
}

#[test]
fn presentation_reconnect_reports_actual_state_without_repeating_open() {
    let (controller, _events, addr) = start_controller(0);
    let port = addr_port(&addr);
    let (agent, _agent_events) = start_presentation_agent(agent_settings(port, "show-reconnect", "Show reconnect", true), SECRET);
    wait_snapshot(&controller, 5.0, |s| s.agents.get("show-reconnect").is_some_and(|a| a.state == AgentConnectionState::Online))
        .expect("Agent не подключился");
    controller.open_presentation(targets(&controller, &["show-reconnect"]), 81, 12, presentation_file("deck.pptx")).unwrap();
    assert!(matches!(wait_presentation_command(&agent).1, PresentationCommand::Open { .. }));
    agent.publish_presentation(presentation_status(81, 12, PresentationPhase::Shown, presentation_file("deck.pptx")));
    wait_snapshot(&controller, 5.0, |s| s.presentations.get("show-reconnect").is_some_and(|p| p.phase == PresentationPhase::Shown))
        .expect("Shown не доставлен");
    agent.simulate_drop();
    wait_snapshot(&controller, 5.0, |s| s.presentations.get("show-reconnect").is_some_and(|p| !p.confirmed))
        .expect("Offline не сделал состояние неподтверждённым");
    wait_snapshot(&controller, 8.0, |s| {
        s.agents.get("show-reconnect").is_some_and(|a| a.state == AgentConnectionState::Online)
            && s.presentations.get("show-reconnect").is_some_and(|p| p.phase == PresentationPhase::Shown && p.confirmed)
    })
    .expect("фактическое состояние не сообщено после reconnect");
    std::thread::sleep(Duration::from_millis(250));
    assert!(agent.drain_presentation_commands().is_empty(), "reconnect не должен повторять Open");
    agent.stop();
    controller.stop();
}

#[test]
fn presentation_rejects_legacy_agent_and_ignores_stale_session() {
    let (controller, events, addr) = start_controller(0);
    let rt = tokio::runtime::Runtime::new().unwrap();
    let raw = rt.block_on(raw_auth(&addr, "legacy-show", SECRET)).unwrap();
    assert!(raw.ok());
    let legacy_session = raw.session;
    controller.open_presentation(vec![("legacy-show".to_string(), legacy_session)], 91, 20, presentation_file("deck.pptx")).unwrap();
    let rejected = wait_controller(&events, 5.0, |ev| {
        matches!(
            ev,
            FleetEvent::PresentationRejected { agent_id, error, .. }
                if agent_id == "legacy-show" && error.contains("не поддерживает")
        )
    })
    .expect("старый Agent не отклонён по capability");
    assert!(matches!(rejected, FleetEvent::PresentationRejected { .. }));
    assert!(
        controller.snapshot().presentations.get("legacy-show").is_none_or(|p| p.phase != PresentationPhase::Failed),
        "отказ команды не должен выдаваться за физическое состояние показа"
    );

    let session = raw.session;
    let mut ws = raw.ws.unwrap();
    let mut stale = presentation_status(92, 21, PresentationPhase::Shown, presentation_file("stale.pptx"));
    stale.session_id = session + 1000;
    rt.block_on(ws.send(Message::Text(serde_json::to_string(&AgentToController::PresentationState { status: stale.clone() }).unwrap().into()))).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    assert!(controller.snapshot().presentations.get("legacy-show").is_none_or(|p| p.show_id != 21));
    stale.session_id = session;
    rt.block_on(ws.send(Message::Text(serde_json::to_string(&AgentToController::PresentationState { status: stale }).unwrap().into()))).unwrap();
    wait_snapshot(&controller, 5.0, |s| s.presentations.get("legacy-show").is_some_and(|p| p.show_id == 21 && p.confirmed))
        .expect("состояние актуальной сессии не принято");
    drop(ws);
    controller.stop();
}

#[test]
fn new_agent_does_not_send_presentation_messages_to_legacy_controller() {
    let (addr_tx, addr_rx) = channel();
    let server = std::thread::spawn(move || {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            addr_tx.send(listener.local_addr().unwrap().port()).unwrap();
            let (tcp, _) = listener.accept().await.unwrap();
            let acceptor = tokio_rustls::TlsAcceptor::from(test_identity().server_config().unwrap());
            let tls = acceptor.accept(tcp).await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(tls).await.unwrap();
            let hello = ws.next().await.unwrap().unwrap();
            let Message::Text(hello) = hello else { panic!("ожидался Hello") };
            let AgentToController::Hello(hello) = serde_json::from_str(hello.as_str()).unwrap() else { panic!("ожидался Hello") };
            assert!(hello.capabilities.remote_show);
            let ack = serde_json::json!({
                "t": "HelloAck",
                "protocol_version": FLEET_PROTOCOL_VERSION,
                "challenge": "00".repeat(32),
                "file_transfer": true
            });
            ws.send(Message::Text(ack.to_string().into())).await.unwrap();
            let auth = ws.next().await.unwrap().unwrap();
            assert!(matches!(auth, Message::Text(_)));
            let auth_ok = serde_json::json!({"t": "AuthResult", "ok": true, "reason": ""});
            ws.send(Message::Text(auth_ok.to_string().into())).await.unwrap();
            let registered = serde_json::json!({"t": "Registered", "session_id": 5, "heartbeat_secs": 5, "file_transfer": true});
            ws.send(Message::Text(registered.to_string().into())).await.unwrap();
            let ping = ControllerToAgent::Command { command_id: 9, command: FleetCommand::Ping };
            ws.send(Message::Text(serde_json::to_string(&ping).unwrap().into())).await.unwrap();
            let end = Instant::now() + Duration::from_secs(2);
            let mut answered = false;
            while Instant::now() < end {
                let next = tokio::time::timeout(Duration::from_millis(200), ws.next()).await;
                let Ok(Some(Ok(Message::Text(text)))) = next else { continue };
                let message: AgentToController = serde_json::from_str(text.as_str()).unwrap();
                assert!(!matches!(message, AgentToController::PresentationState { .. }), "старый Controller получил неизвестное сообщение");
                answered |= matches!(message, AgentToController::CommandResult { command_id: 9, status: CommandOutcome::Ok, .. });
                if answered {
                    break;
                }
            }
            assert!(answered, "обычная диагностическая команда не работает со старым Controller");
            let _ = ws.close(None).await;
        });
    });
    let port = addr_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    let (agent, _events) = start_presentation_agent(agent_settings(port, "new-agent-old-controller", "New Agent", false), SECRET);
    server.join().unwrap();
    agent.stop();
}

#[test]
fn only_commands_of_the_current_authorized_session_are_released() {
    use crate::fleet::agent::current_presentation_commands;
    let command = PresentationCommand::Close { operation_id: 7, show_id: 9 };
    assert!(current_presentation_commands(vec![(1, 1, command.clone())], 2, 1).is_empty());
    assert_eq!(
        current_presentation_commands(vec![(2, 3, command.clone())], 2, 3),
        vec![(2, 3, command.clone())],
        "session и connection epoch сохраняются до принятия команды"
    );
    assert!(
        current_presentation_commands(vec![(2, 2, command.clone())], 2, 3).is_empty(),
        "повторно использованный числовой SessionId не воскрешает старый epoch"
    );
    assert!(
        current_presentation_commands(vec![(1, 1, command)], 0, 0).is_empty(),
        "при отсутствии сессии старые команды не исполняются"
    );
}

#[test]
fn session_change_between_dequeue_and_acceptance_rejects_the_command() {
    use crate::fleet::agent::presentation_command_session_ok;
    // Команда извлечена в сессии 4, но до принятия AgentShow уже подключился
    // как сессия 5. Сохранённый session_id не даёт исполнить старую команду.
    assert!(!presentation_command_session_ok(4, 5));
    assert!(!presentation_command_session_ok(0, 5));
    assert!(presentation_command_session_ok(5, 5));
}

#[test]
fn stale_queued_open_from_previous_session_is_not_executed_after_reconnect() {
    use crate::fleet::agent::current_presentation_commands;
    let (controller, _events, addr) = start_controller(0);
    let port = addr_port(&addr);
    let (agent, _agent_events) = start_presentation_agent(agent_settings(port, "show-stale-open", "Stale Open", true), SECRET);
    wait_snapshot(&controller, 5.0, |s| {
        s.agents.get("show-stale-open").is_some_and(|a| a.state == AgentConnectionState::Online)
    })
    .expect("Agent не подключился");
    let old_session = agent.current_session();
    controller
        .open_presentation(vec![("show-stale-open".to_string(), old_session)], 111, 31, presentation_file("old.pptx"))
        .unwrap();
    // Даём команде попасть в очередь Agent, но не забираем её: UI в этом
    // тесте не работает, поэтому очередь переживает переподключение.
    std::thread::sleep(Duration::from_millis(300));
    assert!(old_session > 0);
    assert!(old_session > 0);
    agent.simulate_drop();
    wait_snapshot(&controller, 8.0, |s| {
        s.agents.get("show-stale-open").is_some_and(|a| {
            a.state == AgentConnectionState::Online && a.session_id != old_session
        })
    })
    .expect("Agent не переподключился");
    let new_session = agent.current_session();
    assert!(new_session > 0 && new_session != old_session);
    let released = current_presentation_commands(
        agent.drain_presentation_commands(),
        new_session,
        agent.current_session_epoch(),
    );
    assert!(
        released.is_empty(),
        "Open старой сессии не должен исполняться после переподключения"
    );
    agent.stop();
    controller.stop();
}

#[test]
fn slide_goto_and_actual_position_use_current_session() {
    let (controller, _events, addr) = start_controller(0);
    let port = addr_port(&addr);
    let (agent, _agent_events) = start_presentation_agent(agent_settings(port, "slide-agent", "Slide Agent", false), SECRET);
    wait_snapshot(&controller, 5.0, |s| s.agents.get("slide-agent").is_some_and(|a| a.state == AgentConnectionState::Online))
        .expect("Agent не подключился");
    let session = agent.current_session();
    controller.go_to_slide(vec![("slide-agent".into(), session)], 201, 40, 7).unwrap();
    let command = wait_presentation_command(&agent);
    assert_eq!(command, (session, PresentationCommand::GoToSlide { operation_id: 201, show_id: 40, slide_number: 7 }));
    let mut status = presentation_status(201, 40, PresentationPhase::Shown, presentation_file("deck.pptx"));
    status.session_id = session;
    status.current_slide = Some(7);
    status.total_slides = Some(24);
    status.state_seq = 4;
    agent.publish_presentation(status);
    wait_snapshot(&controller, 5.0, |s| {
        s.presentations.get("slide-agent").is_some_and(|presentation| {
            presentation.current_slide == Some(7)
                && presentation.total_slides == Some(24)
                && presentation.state_seq == 4
                && presentation.session_id == session
        })
    })
    .expect("фактическая позиция не доставлена Controller");
    agent.stop();
    controller.stop();
}

#[test]
fn scene_status_roundtrip_keeps_controller_responsive() {
    let (controller, events, addr) = start_controller(0);
    let port = addr_port(&addr);
    let (agent, _agent_events) =
        start_presentation_agent(agent_settings(port, "scene-a", "Scene A", false), SECRET);
    wait_snapshot(&controller, 5.0, |s| {
        s.agents
            .get("scene-a")
            .is_some_and(|a| a.state == AgentConnectionState::Online)
    })
    .expect("Agent не подключился");
    let session = agent.current_session();
    assert!(session > 0);
    let scene = SceneState {
        kind: SceneKind::Timer,
        timer: Some(SceneTimer {
            countdown: true,
            total: 300,
            elapsed_ms: 5_000,
            running: true,
            revision: 4_242,
        }),
        revision: 4_242,
    };
    controller
        .send_scene(vec![("scene-a".into(), session)], 4_242, scene.clone())
        .unwrap();
    let (operation_id, delivered) = wait_scene_command(&agent);
    assert_eq!(operation_id, 4_242);
    assert_eq!(delivered, scene);
    let _ = agent.publish_scene_status(session, operation_id, true, true, scene.clone(), None);
    wait_snapshot(&controller, 5.0, |s| {
        s.scenes
            .get("scene-a")
            .is_some_and(|(scene_session, stored)| {
                *scene_session == session && stored.revision == scene.revision
            })
    })
    .expect("SceneStatus не обновил снимок Controller");

    // Controller не заблокирован: обычная команда проходит после сцены.
    controller
        .send_command(vec!["scene-a".into()], FleetCommand::Ping)
        .unwrap();
    wait_snapshot(&controller, 5.0, |s| {
        s.results
            .get("scene-a")
            .is_some_and(|result| result.contains("pong"))
            && s.agents
                .get("scene-a")
                .is_some_and(|agent| agent.state == AgentConnectionState::Online)
    })
    .expect("Controller не выполнил следующую команду после SceneStatus");

    // Heartbeat доказывает, что поток Controller не завис после SceneStatus.
    assert!(
        wait_controller(&events, 7.0, |event| {
            matches!(
                event,
                FleetEvent::AgentActivity {
                    agent_id,
                    heartbeat: true,
                    ..
                } if agent_id == "scene-a"
            )
        })
        .is_some(),
        "Controller перестал обрабатывать heartbeat после SceneStatus"
    );

    agent.stop();
    controller.stop();
    let deadline = Instant::now() + Duration::from_secs(5);
    while (!agent.finished() || !controller.finished()) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(agent.finished(), "Agent не завершился после SceneStatus");
    assert!(
        controller.finished(),
        "Controller не завершился после SceneStatus (возможен deadlock)"
    );
}

#[test]
fn legacy_agent_does_not_receive_slide_commands() {
    let (controller, events, addr) = start_controller(0);
    let rt = tokio::runtime::Runtime::new().unwrap();
    let raw = rt.block_on(raw_auth(&addr, "legacy-slide", SECRET)).unwrap();
    controller.go_to_slide(vec![("legacy-slide".into(), raw.session)], 202, 41, 2).unwrap();
    let rejected = wait_controller(&events, 5.0, |event| {
        matches!(event, FleetEvent::PresentationRejected { operation_id: 202, error, .. } if error.contains("синхронизацию"))
    });
    assert!(rejected.is_some(), "старый Agent не отклонён по slide_sync");
    wait_snapshot(&controller, 5.0, |s| {
        s.agents.get("legacy-slide").is_some_and(|a| a.state == AgentConnectionState::Online)
    })
    .expect("legacy Agent не подключился");
    let mut ws = raw.ws.unwrap();
    let result = rt.block_on(async {
        tokio::time::timeout(Duration::from_millis(300), ws.next()).await
    });
    if let Ok(Some(Ok(Message::Text(text)))) = result {
        let message: AgentToController = serde_json::from_str(text.as_str()).unwrap();
        assert!(!matches!(message, AgentToController::PresentationState { .. }));
    }
    drop(ws);
    controller.stop();
}
