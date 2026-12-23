use super::*;

fn multi_group() -> (ShowCoordinator, Instant) {
    let mut c = ShowCoordinator::default();
    c.start_with_modes(
        1,
        file(),
        vec![seed("a", 10), seed("b", 20), seed("second_pse", 30)],
        &BTreeMap::from([("second_pse".to_string(), DisplayMode::Pse)]),
    );
    for agent in ["a", "b"] {
        c.authorize_session(agent, 1);
        c.update_native_action_capability(agent, true);
        c.update_slide_animation_capability(agent, true);
        c.update_absolute_click_capability(agent, true);
    }
    c.authorize_session("second_pse", 1);
    c.update_native_action_capability("second_pse", true);
    let now = Instant::now();
    c.on_status("a", &status_click(10, 1, 0, 4, 0, 1), now);
    c.on_status("b", &status_click(20, 1, 0, 4, 0, 1), now);
    c.on_status("second_pse", &second_pse_status(30, 1, 0, 1), now);
    let active = c.active.as_mut().unwrap();
    active.total_slides = Some(3);
    active.local_engine_generation = EngineGeneration(7);
    active.local_engine_phase = crate::playback::PlaybackPhase::Active;
    active.operator_observed = Some(PlaybackPosition {
        slide: Some(1),
        click: Some(0),
        click_count: Some(4),
    });
    active.operator_observed_at = Some(now);
    (c, now)
}

fn native_group() -> (ShowCoordinator, Instant) {
    let (mut coordinator, now) = multi_group();
    coordinator.active.as_mut().unwrap().participants.remove("second_pse");
    (coordinator, now)
}

fn local_outcome(
    effect_id: u64,
    action: crate::playback::PlaybackNavAction,
    outcome: NavigationOutcome,
    before: (u32, i32, bool),
    after: (u32, i32, bool),
) -> LocalNavigationOutcome {
    fn position(value: (u32, i32, bool)) -> NavigationPosition {
        NavigationPosition {
            slide: Some(value.0),
            step: Some(value.1),
            step_count: Some(4),
            animation_running: Some(value.2),
        }
    }
    LocalNavigationOutcome {
        effect_id,
        engine_generation: 7,
        group_id: 1,
        material_sha256: file().sha256,
        authority_epoch: 0,
        action,
        observation: crate::playback::NavigationObservation {
            outcome,
            before: position(before),
            after: position(after),
            execution_ms: Some(1),
        },
    }
}

fn observe_pse_after(c: &mut ShowCoordinator, after: (u32, i32, bool), now: Instant) {
    let Some(participant) = c.active().and_then(|active| active.participants.get("second_pse")) else { return };
    let sequence = participant.state_seq.saturating_add(1);
    let mut status = second_pse_status(30, after.0, 0, sequence);
    status.semantic_step = Some(after.1);
    status.semantic_step_count = Some(4);
    status.semantic_animation_running = Some(after.2);
    c.on_status("second_pse", &status, now);
}

fn semantic(
    c: &mut ShowCoordinator,
    effect_id: u64,
    outcome: NavigationOutcome,
    before: (u32, i32, bool),
    after: (u32, i32, bool),
    now: Instant,
    next: &mut dyn FnMut() -> u64,
) -> NavigationPlan {
    observe_pse_after(c, after, now);
    c.begin_local_navigation(
        effect_id,
        crate::playback::PlaybackNavAction::Next,
        7,
        now,
        next,
    )
    .unwrap();
    c.complete_local_navigation(
        local_outcome(
            effect_id,
            crate::playback::PlaybackNavAction::Next,
            outcome,
            before,
            after,
        ),
        now,
        next,
    )
    .unwrap()
}

fn ack(
    c: &mut ShowCoordinator,
    agent: &str,
    show_id: u64,
    operation_id: u64,
    slide: u32,
    click: i32,
    seq: u64,
    now: Instant,
    next: &mut dyn FnMut() -> u64,
) -> NavigationPlan {
    ack_with_count(c, agent, show_id, operation_id, slide, click, 4, seq, now, next)
}

fn ack_with_count(
    c: &mut ShowCoordinator,
    agent: &str,
    show_id: u64,
    operation_id: u64,
    slide: u32,
    click: i32,
    count: i32,
    seq: u64,
    now: Instant,
    next: &mut dyn FnMut() -> u64,
) -> NavigationPlan {
    c.on_status_reconciled(
        agent,
        &status_click(show_id, slide, click, count, operation_id, seq),
        now,
        next,
    )
}

fn previous_semantic(
    c: &mut ShowCoordinator,
    effect_id: u64,
    before: (u32, i32, bool),
    after: (u32, i32, bool),
    now: Instant,
    next: &mut dyn FnMut() -> u64,
) -> NavigationPlan {
    observe_pse_after(c, after, now);
    c.begin_local_navigation(
        effect_id,
        crate::playback::PlaybackNavAction::Previous,
        7,
        now,
        next,
    )
    .unwrap();
    c.complete_local_navigation(
        local_outcome(
            effect_id,
            crate::playback::PlaybackNavAction::Previous,
            NavigationOutcome::PreviousStep,
            before,
            after,
        ),
        now,
        next,
    )
    .unwrap()
}

fn sent(c: &mut ShowCoordinator, plan: &NavigationPlan, now: Instant) {
    for command in &plan.native_actions {
        c.native_action_dispatch_result(&command.agent_id, command.operation_id, Ok(()), now);
    }
}

#[test]
fn acknowledgements_are_independent_per_native_agent() {
    let (mut c, now) = multi_group();
    let mut id = 10_000;
    let mut next = || { id += 1; id };
    let plan = semantic(
        &mut c,
        101,
        NavigationOutcome::AnimationStarted,
        (1, 0, false),
        (1, 1, true),
        now,
        &mut next,
    );
    sent(&mut c, &plan, now);
    assert_eq!(plan.native_actions.len(), 2);
    assert!(plan.commands.is_empty(), "PSE не получает animation step");
    let op_a = plan.native_actions.iter().find(|command| command.agent_id == "a").unwrap().operation_id;
    let op_b = plan.native_actions.iter().find(|command| command.agent_id == "b").unwrap().operation_id;
    assert_ne!(op_a, op_b);

    ack(&mut c, "a", 10, op_a, 1, 1, 2, now, &mut next);
    assert_eq!(c.active().unwrap().native_actions.len(), 1);
    assert_eq!(c.active().unwrap().native_actions[0].authority_agent, "b");
    assert_eq!(
        c.active().unwrap().last_navigation.as_ref().unwrap().synchronization,
        NavigationSynchronization::ActionSent,
        "ACK A не подтверждает B"
    );
    let snapshot = c.playback_snapshot(1);
    assert_eq!(
        snapshot.agent_navigation.iter().find(|agent| agent.agent_id == "a").unwrap().phase,
        AgentNavigationPhase::AnimationStepObserved
    );
    assert_eq!(
        snapshot.agent_navigation.iter().find(|agent| agent.agent_id == "b").unwrap().phase,
        AgentNavigationPhase::ActionSent
    );

    ack(&mut c, "a", 10, op_a, 1, 1, 2, now, &mut next);
    assert_eq!(c.active().unwrap().native_actions.len(), 1, "duplicate ACK не завершает B");
    ack(&mut c, "b", 20, op_b, 1, 1, 2, now, &mut next);
    assert!(c.active().unwrap().native_actions.is_empty());
    assert_eq!(
        c.active().unwrap().last_navigation.as_ref().unwrap().synchronization,
        NavigationSynchronization::AnimationStepObserved
    );
}

#[test]
fn slow_agent_does_not_block_operator_or_fast_agent() {
    let (mut c, now) = multi_group();
    let mut id = 11_000;
    let mut next = || { id += 1; id };
    let first = semantic(&mut c, 201, NavigationOutcome::AnimationStarted, (1, 0, false), (1, 1, true), now, &mut next);
    sent(&mut c, &first, now);
    let op_a = first.native_actions.iter().find(|command| command.agent_id == "a").unwrap().operation_id;
    ack(&mut c, "a", 10, op_a, 1, 1, 2, now, &mut next);

    let second = semantic(&mut c, 202, NavigationOutcome::AnimationStarted, (1, 1, false), (1, 2, true), now, &mut next);
    assert_eq!(second.native_actions.len(), 1);
    assert_eq!(second.native_actions[0].agent_id, "a");
    let third = semantic(&mut c, 203, NavigationOutcome::AnimationStarted, (1, 2, false), (1, 3, true), now, &mut next);
    assert!(third.native_actions.is_empty());
    let active = c.active().unwrap();
    assert_eq!(active.current_navigation.as_ref().unwrap().effect_id, 203);
    assert!(active.local_navigation.is_empty());
    assert_eq!(active.native_actions.iter().filter(|tracking| tracking.authority_agent == "a").count(), 2);
    assert_eq!(active.native_actions.iter().filter(|tracking| tracking.authority_agent == "b").count(), 3);

    ack(&mut c, "a", 10, second.native_actions[0].operation_id, 1, 2, 3, now, &mut next);
    let pumped = c.pump_native_actions(Some("a"), now);
    assert_eq!(pumped.native_actions.len(), 1);
    assert_eq!(pumped.native_actions[0].agent_id, "a");
    assert!(c.active().unwrap().native_actions.iter().any(|tracking| tracking.authority_agent == "b"));
}

#[test]
fn per_agent_and_local_queues_are_bounded_without_losing_accepted_intents() {
    let (mut c, now) = multi_group();
    let mut id = 12_000;
    let mut next = || { id += 1; id };
    for effect in 1..=8 {
        let _ = semantic(
            &mut c,
            effect,
            NavigationOutcome::AnimationStarted,
            (1, 0, false),
            (1, 1, true),
            now,
            &mut next,
        );
    }
    let active = c.active().unwrap();
    for agent in ["a", "b"] {
        assert_eq!(
            active.native_actions.iter().filter(|tracking| tracking.authority_agent == agent).count(),
            MAX_NATIVE_ACTIONS_PER_AGENT
        );
        assert!(active.participants[agent].native_navigation.requires_reconciliation);
    }
    assert!(active.native_actions.len() <= MAX_NATIVE_ACTIONS);

    let (mut local, _) = multi_group();
    for effect in 100..100 + MAX_LOCAL_NAVIGATION_INTENTS as u64 {
        local.begin_local_navigation(effect, crate::playback::PlaybackNavAction::Next, 7, now, &mut next).unwrap();
    }
    assert_eq!(local.active().unwrap().local_navigation.len(), MAX_LOCAL_NAVIGATION_INTENTS);
    assert!(local.begin_local_navigation(999, crate::playback::PlaybackNavAction::Next, 7, now, &mut next).is_err());
    for effect in 100..100 + MAX_LOCAL_NAVIGATION_INTENTS as u64 {
        local.cancel_local_navigation(effect, NavigationOutcome::Cancelled);
        let _ = local.drain_local_navigation(now, &mut next).unwrap();
    }
    assert!(local.active().unwrap().local_navigation.is_empty());
    assert!(local.active().unwrap().navigation_history.len() <= MAX_NAVIGATION_HISTORY);
}

#[test]
fn out_of_order_local_outcomes_apply_only_in_authoritative_fifo_order() {
    let (mut c, now) = native_group();
    let mut id = 13_000;
    let mut next = || { id += 1; id };
    for effect in [301, 302, 303] {
        c.begin_local_navigation(effect, crate::playback::PlaybackNavAction::Next, 7, now, &mut next).unwrap();
    }
    let second = local_outcome(302, crate::playback::PlaybackNavAction::Next, NavigationOutcome::AnimationStarted, (1, 1, false), (1, 2, true));
    let third = local_outcome(303, crate::playback::PlaybackNavAction::Next, NavigationOutcome::SlideChanged, (1, 2, false), (2, 2, false));
    assert!(c.complete_local_navigation(second, now, &mut next).unwrap().native_actions.is_empty());
    assert!(c.complete_local_navigation(third, now, &mut next).unwrap().commands.is_empty());
    assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(1));
    assert!(c.active().unwrap().last_navigation.is_none());

    let first = local_outcome(301, crate::playback::PlaybackNavAction::Next, NavigationOutcome::AnimationStarted, (1, 0, false), (1, 1, true));
    let first_dispatch = c.complete_local_navigation(first, now, &mut next).unwrap();
    assert_eq!(first_dispatch.native_actions.len(), 2, "первый semantic start сохранён");
    assert!(first_dispatch.commands.is_empty());
    let second_dispatch = c.drain_local_navigation(now, &mut next).unwrap();
    assert!(second_dispatch.native_actions.is_empty(), "второй start ждёт ACK первого in-flight");
    assert!(second_dispatch.commands.is_empty());
    assert_eq!(c.active().unwrap().native_actions.len(), 4);
    let third_dispatch = c.drain_local_navigation(now, &mut next).unwrap();
    assert!(third_dispatch.native_actions.is_empty());
    assert!(third_dispatch.commands.is_empty());
    let active = c.active().unwrap();
    assert!(active.local_navigation.is_empty());
    assert_eq!(active.last_navigation.as_ref().unwrap().effect_id, 303);
    assert_eq!(active.target_slide, ShowPosition::Indexed(2));
    assert_eq!(active.target_click, None);
    assert_ne!(active.target_click, active.operator_observed.and_then(|position| position.click));
}

#[test]
fn cancelled_head_unblocks_buffered_outcome_and_timeout_has_terminal_result() {
    let (mut c, now) = native_group();
    let mut id = 14_000;
    let mut next = || { id += 1; id };
    for effect in [401, 402] {
        c.begin_local_navigation(effect, crate::playback::PlaybackNavAction::Next, 7, now, &mut next).unwrap();
    }
    let buffered = local_outcome(402, crate::playback::PlaybackNavAction::Next, NavigationOutcome::AnimationStarted, (1, 0, false), (1, 1, true));
    c.complete_local_navigation(buffered, now, &mut next).unwrap();
    c.cancel_local_navigation(401, NavigationOutcome::Cancelled);
    let plan = c.drain_local_navigation(now, &mut next).unwrap();
    assert_eq!(plan.native_actions.len(), 2);
    assert!(c.active().unwrap().local_navigation.is_empty());
    assert_eq!(c.active().unwrap().last_navigation.as_ref().unwrap().effect_id, 402);

    c.begin_local_navigation(403, crate::playback::PlaybackNavAction::Next, 7, now, &mut next).unwrap();
    c.expire(now + LOCAL_NAVIGATION_CONFIRM_TIMEOUT);
    assert_eq!(c.active().unwrap().last_navigation.as_ref().unwrap().outcome, NavigationOutcome::Unconfirmed);
    let late = local_outcome(403, crate::playback::PlaybackNavAction::Next, NavigationOutcome::SlideChanged, (1, 1, false), (2, 0, false));
    assert!(c.complete_local_navigation(late, now, &mut next).unwrap().commands.is_empty());
    assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(1));
}

#[test]
fn slide_change_supersedes_relative_actions_and_waits_for_sent_operation() {
    let (mut c, now) = multi_group();
    let mut id = 15_000;
    let mut next = || { id += 1; id };
    let started = semantic(&mut c, 501, NavigationOutcome::AnimationStarted, (1, 0, false), (1, 1, true), now, &mut next);
    sent(&mut c, &started, now);
    let op_a = started.native_actions.iter().find(|command| command.agent_id == "a").unwrap().operation_id;
    c.begin_local_navigation(502, crate::playback::PlaybackNavAction::GoTo(2), 7, now, &mut next).unwrap();
    let changed = c.complete_local_navigation(
        local_outcome(502, crate::playback::PlaybackNavAction::GoTo(2), NavigationOutcome::SlideChanged, (1, 1, true), (2, 0, false)),
        now,
        &mut next,
    ).unwrap();
    assert!(changed.native_actions.is_empty());
    assert_eq!(changed.commands.len(), 1, "Native GoTo ждёт старый in-flight; PSE идёт сразу");
    assert_eq!(changed.commands[0].agent_id, "second_pse");
    assert!(c.active().unwrap().native_actions.iter().all(|tracking| tracking.superseded));

    let after_ack = ack(&mut c, "a", 10, op_a, 1, 1, 2, now, &mut next);
    assert!(after_ack.native_actions.is_empty(), "старый Next не повторяется");
    assert_eq!(after_ack.commands.len(), 1);
    assert_eq!(after_ack.commands[0].position, ShowPosition::Indexed(2));
    assert_eq!(after_ack.commands[0].click_index, Some(0));
    assert!(after_ack.commands[0].absolute_click);
    let pumped = c.pump_native_actions(Some("a"), now);
    assert!(pumped.native_actions.is_empty() && pumped.commands.is_empty());
    assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(2));
}

#[test]
fn confirmed_same_click_gets_one_bounded_correction_not_blind_next() {
    let (mut c, now) = multi_group();
    let mut id = 16_000;
    let mut next = || { id += 1; id };
    let started = semantic(&mut c, 601, NavigationOutcome::AnimationStarted, (1, 0, false), (1, 1, true), now, &mut next);
    sent(&mut c, &started, now);
    let op_a = started.native_actions.iter().find(|command| command.agent_id == "a").unwrap().operation_id;
    let op_b = started.native_actions.iter().find(|command| command.agent_id == "b").unwrap().operation_id;
    ack(&mut c, "a", 10, op_a, 1, 0, 2, now, &mut next);
    ack(&mut c, "b", 20, op_b, 1, 0, 2, now, &mut next);
    assert_eq!(c.active().unwrap().native_actions.len(), 2);
    assert!(c.active().unwrap().native_actions.iter().all(|tracking| tracking.correction));
    let corrections = c.pump_native_actions(None, now);
    assert_eq!(corrections.native_actions.len(), 2);
    assert!(corrections.native_actions.iter().all(|command| command.action == presentator_fleet::protocol::NativeAction::Next));
    let correction_a = corrections.native_actions.iter().find(|command| command.agent_id == "a").unwrap().operation_id;
    let correction_b = corrections.native_actions.iter().find(|command| command.agent_id == "b").unwrap().operation_id;
    assert_ne!(correction_a, op_a);
    ack(&mut c, "a", 10, correction_a, 1, 1, 3, now, &mut next);
    ack(&mut c, "b", 20, correction_b, 1, 1, 3, now, &mut next);
    assert!(c.active().unwrap().native_actions.is_empty());
    assert_eq!(
        c.active().unwrap().last_navigation.as_ref().unwrap().synchronization,
        NavigationSynchronization::AnimationStepObserved
    );
}

#[test]
fn newer_intent_suppresses_stale_correction_and_unmapped_completion_is_withheld() {
    let (mut c, now) = multi_group();
    let mut id = 17_000;
    let mut next = || { id += 1; id };
    let first = semantic(&mut c, 701, NavigationOutcome::AnimationStarted, (1, 0, false), (1, 1, true), now, &mut next);
    let second = semantic(&mut c, 702, NavigationOutcome::AnimationStarted, (1, 1, false), (1, 2, true), now, &mut next);
    assert!(second.native_actions.is_empty());
    let second_operation = c.active().unwrap().native_actions.iter().find(|tracking| {
        tracking.authority_agent == "a" && tracking.send_state == NativeActionSendState::Queued
    }).unwrap().operation_id;
    let op_a = first.native_actions.iter().find(|command| command.agent_id == "a").unwrap().operation_id;
    ack(&mut c, "a", 10, op_a, 1, 0, 2, now, &mut next);
    assert!(!c.active().unwrap().native_actions.iter().any(|tracking| tracking.correction));
    let completed = semantic(&mut c, 703, NavigationOutcome::AnimationCompleted, (1, 2, true), (1, 2, false), now, &mut next);
    assert_eq!(completed.native_actions.len(), 1);
    assert_eq!(
        completed.native_actions[0].operation_id,
        second_operation,
        "новый пользовательский AnimationStarted изучает mapping одним guarded Next"
    );
    assert!(completed.commands.is_empty());
    ack(&mut c, "a", 10, second_operation, 1, 0, 3, now, &mut next);
    // Следующий scheduler turn не должен отправить unmapped completion.
    let follow_up = c.pump_native_actions(Some("a"), now);
    assert!(follow_up.native_actions.is_empty() && follow_up.commands.is_empty());
    assert!(
        c.active().unwrap().native_actions.iter().all(|tracking| {
            tracking.authority_agent != "a"
        }),
        "unexpected Agent A backlog: {:?}; participant={:?}; pending={:?}; inflight={:?}",
        c.active().unwrap().native_actions,
        c.active().unwrap().participants["a"].native_navigation,
        c.active().unwrap().participants["a"].pending,
        c.active().unwrap().participants["a"].inflight,
    );
    assert!(c.active().unwrap().participants["a"].native_navigation.requires_reconciliation);
    assert_eq!(
        c.active().unwrap().last_navigation.as_ref().map(|last| last.effect_id),
        Some(703),
        "unmapped completion не воскрешает прежний relative intent"
    );
}

#[test]
fn native_timeout_offline_and_stale_identities_never_replay_or_roll_back() {
    let (mut c, now) = multi_group();
    let mut id = 18_000;
    let mut next = || { id += 1; id };
    let first = semantic(&mut c, 801, NavigationOutcome::AnimationStarted, (1, 0, false), (1, 1, true), now, &mut next);
    sent(&mut c, &first, now);
    let op_a = first.native_actions.iter().find(|command| command.agent_id == "a").unwrap().operation_id;
    c.expire(now + NATIVE_ACTION_CONFIRM_TIMEOUT);
    assert!(c.active().unwrap().native_actions.is_empty());
    assert!(c.active().unwrap().participants["a"].native_navigation.requires_reconciliation);
    ack(&mut c, "a", 10, op_a, 2, 0, 2, now, &mut next);
    assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(1));
    assert!(c.active().unwrap().native_actions.is_empty());

    let second = semantic(&mut c, 802, NavigationOutcome::AnimationStarted, (1, 0, false), (1, 1, true), now + Duration::from_secs(6), &mut next);
    let op_b = second.native_actions.iter().find(|command| command.agent_id == "b").unwrap().operation_id;
    let mut stale = status_click(20, 1, 1, 4, op_b, 3);
    stale.session_id = 2;
    c.on_status_reconciled("b", &stale, now + Duration::from_secs(6), &mut next);
    assert!(c.active().unwrap().native_actions.iter().any(|tracking| tracking.operation_id == op_b));
    c.on_offline("b", 1);
    assert!(!c.active().unwrap().native_actions.iter().any(|tracking| tracking.authority_agent == "b"));
    assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(1));
}

#[test]
fn second_pse_mixed_group_and_agent_exclusion_keep_only_current_slide_model() {
    let (mut c, now) = multi_group();
    let mut id = 19_000;
    let mut next = || { id += 1; id };
    let started = semantic(&mut c, 901, NavigationOutcome::AnimationStarted, (1, 0, false), (1, 1, true), now, &mut next);
    assert!(started.commands.is_empty());
    let completed = semantic(&mut c, 902, NavigationOutcome::AnimationCompleted, (1, 1, true), (1, 1, false), now, &mut next);
    assert!(completed.commands.is_empty());
    c.begin_local_navigation(903, crate::playback::PlaybackNavAction::Next, 7, now, &mut next).unwrap();
    let changed = c.complete_local_navigation(
        local_outcome(
            903,
            crate::playback::PlaybackNavAction::Next,
            NavigationOutcome::SlideChanged,
            (1, 1, false),
            (2, 0, false),
        ),
        now,
        &mut next,
    ).unwrap();
    assert!(changed.commands.iter().any(|command| command.agent_id == "second_pse" && command.click_index.is_none()));
    assert!(changed.commands.iter().all(|command| command.position == ShowPosition::Indexed(2)));

    c.exclude_participant("b");
    assert!(!c.active().unwrap().participants.contains_key("b"));
    assert!(!c.active().unwrap().native_actions.iter().any(|tracking| tracking.authority_agent == "b"));
    assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(2));
    let second_pse = c.active().unwrap().participants["second_pse"].state_in_group(c.active().unwrap());
    assert_ne!(second_pse, SlideSyncState::OutOfSync, "отсутствие animation у PSE не является рассинхронизацией");
}

#[test]
fn out_of_order_native_ack_never_applies_older_position_or_duplicates_action() {
    let (mut c, now) = multi_group();
    let mut id = 20_000;
    let mut next = || { id += 1; id };
    let first = semantic(&mut c, 1001, NavigationOutcome::AnimationStarted, (1, 0, false), (1, 1, true), now, &mut next);
    sent(&mut c, &first, now);
    let second = semantic(&mut c, 1002, NavigationOutcome::AnimationStarted, (1, 1, false), (1, 2, true), now, &mut next);
    assert!(second.native_actions.is_empty());
    let first_a = first.native_actions.iter().find(|command| command.agent_id == "a").unwrap().operation_id;
    let second_a = c.active().unwrap().native_actions.iter().find(|tracking| {
        tracking.authority_agent == "a" && tracking.send_state == NativeActionSendState::Queued
    }).unwrap().operation_id;

    ack(&mut c, "a", 10, second_a, 1, 2, 3, now, &mut next);
    assert!(c.active().unwrap().native_actions.iter().any(|tracking| tracking.operation_id == first_a));
    assert!(c.active().unwrap().native_actions.iter().any(|tracking| tracking.operation_id == second_a));
    let after_first = ack(&mut c, "a", 10, first_a, 1, 1, 2, now, &mut next);
    assert!(after_first.native_actions.is_empty());
    assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(1));
    assert_eq!(c.active().unwrap().participants["a"].current_click, Some(2));
    assert!(!c.active().unwrap().native_actions.iter().any(|tracking| tracking.operation_id == first_a));

    ack(&mut c, "a", 10, first_a, 2, 0, 4, now, &mut next);
    assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(1));
    assert!(c.active().unwrap().native_actions.iter().all(|tracking| !tracking.correction));
}

#[test]
fn rapid_series_have_traceable_local_terminals_and_bounded_native_backlog() {
    for (series, inputs, interval_ms) in [(3, 3, 120), (5, 5, 100), (10, 10, 50), (30, 30, 20)] {
        let (mut c, now) = multi_group();
        let mut id = 30_000 + series as u64 * 1000;
        let mut next = || { id += 1; id };
        let mut max_native_depth = 0usize;
        let mut max_local_depth = 0usize;
        for index in 0..inputs {
            let effect = series as u64 * 100 + index as u64;
            let phase = index % 5;
            let (outcome, before, after) = match phase {
                0 | 2 => (NavigationOutcome::AnimationStarted, (1, 0, false), (1, 1, true)),
                1 | 3 => (NavigationOutcome::AnimationCompleted, (1, 1, true), (1, 1, false)),
                _ => (NavigationOutcome::SlideChanged, (1, 1, false), (2, 0, false)),
            };
            c.begin_local_navigation(effect, crate::playback::PlaybackNavAction::Next, 7, now + Duration::from_millis(index as u64 * interval_ms), &mut next).unwrap();
            max_local_depth = max_local_depth.max(c.active().unwrap().local_navigation.len());
            let plan = c.complete_local_navigation(
                local_outcome(effect, crate::playback::PlaybackNavAction::Next, outcome, before, after),
                now + Duration::from_millis(index as u64 * interval_ms),
                &mut next,
            ).unwrap();
            sent(&mut c, &plan, now + Duration::from_millis(index as u64 * interval_ms));
            let active = c.active().unwrap();
            max_native_depth = max_native_depth.max(active.native_actions.len());
            assert!(active.local_navigation.is_empty(), "series={series} input={index} accepted intent has terminal");
            assert_eq!(active.current_navigation.as_ref().unwrap().effect_id, effect);
        }
        let active = c.active().unwrap();
        assert_eq!(active.navigation_history.len(), inputs);
        assert!(max_native_depth <= MAX_NATIVE_ACTIONS);
        assert!(active.native_actions.iter().all(|tracking| {
            active.native_actions.iter().filter(|candidate| candidate.authority_agent == tracking.authority_agent).count()
                <= MAX_NATIVE_ACTIONS_PER_AGENT
        }));
        assert!(max_local_depth <= 1);
        assert_eq!(active.last_navigation.as_ref().unwrap().effect_id, series as u64 * 100 + inputs as u64 - 1);
    }
}

#[test]
fn transport_rejection_cancels_only_affected_agent_relative_backlog() {
    let (mut c, now) = multi_group();
    let mut id = 40_000;
    let mut next = || { id += 1; id };
    let first = semantic(&mut c, 1101, NavigationOutcome::AnimationStarted, (1, 0, false), (1, 1, true), now, &mut next);
    sent(&mut c, &first, now);
    let _ = semantic(&mut c, 1102, NavigationOutcome::AnimationStarted, (1, 1, false), (1, 2, true), now, &mut next);
    let op_a = first.native_actions.iter().find(|command| command.agent_id == "a").unwrap().operation_id;
    c.native_action_dispatch_result("a", op_a, Err("очередь команд Agent заполнена".into()), now);
    assert!(!c.active().unwrap().native_actions.iter().any(|tracking| tracking.authority_agent == "a"));
    assert!(c.active().unwrap().participants["a"].native_navigation.requires_reconciliation);
    assert!(c.active().unwrap().native_actions.iter().any(|tracking| tracking.authority_agent == "b"));
    assert!(c.pump_native_actions(Some("a"), now).native_actions.is_empty());
    ack(&mut c, "a", 10, op_a, 1, 1, 2, now, &mut next);
    assert!(c.active().unwrap().native_actions.iter().all(|tracking| !tracking.correction));
}

#[test]
fn focus_warning_does_not_turn_confirmed_native_step_into_failure() {
    let (mut c, now) = multi_group();
    let mut id = 41_000;
    let mut next = || { id += 1; id };
    let plan = semantic(&mut c, 1201, NavigationOutcome::AnimationStarted, (1, 0, false), (1, 1, true), now, &mut next);
    sent(&mut c, &plan, now);
    let op_a = plan.native_actions.iter().find(|command| command.agent_id == "a").unwrap().operation_id;
    let mut status = status_click(10, 1, 1, 4, op_a, 2);
    status.focus = PresentationFocus::Unconfirmed;
    status.error = Some("keyboard focus unconfirmed".into());
    c.on_status_reconciled("a", &status, now, &mut next);
    assert_eq!(
        c.active().unwrap().participants["a"].native_navigation.last_outcome.as_deref(),
        Some("animation_step_observed")
    );
    assert!(!c.active().unwrap().participants["a"].native_navigation.requires_reconciliation);
}

#[test]
fn buffered_slide_change_and_next_animation_use_separate_ordered_dispatch_turns() {
    let (mut c, now) = native_group();
    let mut id = 42_000;
    let mut next = || { id += 1; id };
    c.begin_local_navigation(1301, crate::playback::PlaybackNavAction::GoTo(2), 7, now, &mut next).unwrap();
    c.begin_local_navigation(1302, crate::playback::PlaybackNavAction::Next, 7, now, &mut next).unwrap();
    let later = local_outcome(1302, crate::playback::PlaybackNavAction::Next, NavigationOutcome::AnimationStarted, (2, 0, false), (2, 1, true));
    assert!(c.complete_local_navigation(later, now, &mut next).unwrap().native_actions.is_empty());
    let slide = c.complete_local_navigation(
        local_outcome(1301, crate::playback::PlaybackNavAction::GoTo(2), NavigationOutcome::SlideChanged, (1, 1, false), (2, 0, false)),
        now,
        &mut next,
    ).unwrap();
    assert!(slide.native_actions.is_empty());
    assert_eq!(slide.commands.len(), 2, "оба Native получают absolute slide первым turn");
    let animation = c.drain_local_navigation(now, &mut next).unwrap();
    assert!(animation.commands.is_empty());
    assert!(animation.native_actions.is_empty(), "Next ждёт ACK абсолютной смены слайда");
    assert_eq!(c.active().unwrap().native_actions.len(), 2);
    for agent in ["a", "b"] {
        let operation = slide.commands.iter().find(|command| command.agent_id == agent).unwrap().operation_id;
        ack(&mut c, agent, if agent == "a" { 10 } else { 20 }, operation, 2, 0, 10, now, &mut next);
    }
    let dispatched = c.pump_native_actions(None, now);
    assert_eq!(dispatched.native_actions.len(), 2, "после absolute ACK выполняется отложенный AnimationStarted");
    assert!(dispatched.native_actions.iter().all(|command| command.action == presentator_fleet::protocol::NativeAction::Next));
}

#[test]
fn close_cancels_native_backlog_and_pump_never_restarts_navigation() {
    let (mut c, now) = multi_group();
    let mut id = 43_000;
    let mut next = || { id += 1; id };
    let first = semantic(&mut c, 1401, NavigationOutcome::AnimationStarted, (1, 0, false), (1, 1, true), now, &mut next);
    sent(&mut c, &first, now);
    let _ = semantic(&mut c, 1402, NavigationOutcome::AnimationStarted, (1, 1, false), (1, 2, true), now, &mut next);
    assert!(!c.active().unwrap().native_actions.is_empty());
    let close = c.close_active();
    assert_eq!(close.close.len(), 3);
    assert!(c.active().unwrap().closing);
    assert!(c.active().unwrap().native_actions.is_empty());
    let pumped = c.pump_native_actions(None, now);
    assert!(pumped.native_actions.is_empty() && pumped.commands.is_empty());
}

#[test]
fn new_semantic_intent_cancels_already_queued_stale_correction() {
    let (mut c, now) = multi_group();
    let mut id = 44_000;
    let mut next = || { id += 1; id };
    let first = semantic(&mut c, 1501, NavigationOutcome::AnimationStarted, (1, 0, false), (1, 1, true), now, &mut next);
    sent(&mut c, &first, now);
    let op_a = first.native_actions.iter().find(|command| command.agent_id == "a").unwrap().operation_id;
    ack(&mut c, "a", 10, op_a, 1, 0, 2, now, &mut next);
    assert!(c.active().unwrap().native_actions.iter().any(|tracking| tracking.correction));
    let _ = semantic(&mut c, 1502, NavigationOutcome::AnimationStarted, (1, 1, false), (1, 2, true), now, &mut next);
    assert!(!c.active().unwrap().native_actions.iter().any(|tracking| tracking.correction));
    assert!(c.active().unwrap().native_action_history.iter().any(|terminal| {
        terminal.tracking.correction && terminal.result == NativeActionResult::Cancelled
    }));
    assert!(c.active().unwrap().native_actions.iter().any(|tracking| {
        tracking.navigation_intent_id != Some(1501) && !tracking.correction
    }));
}

#[test]
fn queued_action_refreshes_baseline_from_latest_confirmed_agent_position() {
    let (mut c, now) = multi_group();
    let mut id = 45_000;
    let mut next = || { id += 1; id };
    let first = semantic(&mut c, 1601, NavigationOutcome::AnimationStarted, (1, 0, false), (1, 1, true), now, &mut next);
    sent(&mut c, &first, now);
    let _ = semantic(&mut c, 1602, NavigationOutcome::AnimationStarted, (1, 1, false), (1, 2, true), now, &mut next);
    let op_a = first.native_actions.iter().find(|command| command.agent_id == "a").unwrap().operation_id;
    ack(&mut c, "a", 10, op_a, 1, 1, 2, now, &mut next);
    let queued = c.active().unwrap().native_actions.iter().find(|tracking| {
        tracking.authority_agent == "a" && tracking.send_state == NativeActionSendState::Queued
    }).expect("second NativeAction queued");
    assert_eq!(queued.baseline_click, Some(0), "enqueue baseline is only provisional");
    let dispatched = c.pump_native_actions(Some("a"), now);
    assert_eq!(dispatched.native_actions.len(), 1);
    let tracking = c.active().unwrap().native_actions.iter().find(|tracking| {
        tracking.operation_id == dispatched.native_actions[0].operation_id
    }).unwrap();
    assert_eq!(tracking.baseline_slide, Some(1));
    assert_eq!(tracking.baseline_click, Some(1));
    let second_intent = c.active().unwrap().navigation_history.iter().find(|intent| intent.effect_id == 1602).unwrap().operation_id;
    assert_eq!(tracking.navigation_intent_id, Some(second_intent));
}

#[test]
fn late_ack_timeout_and_tick_timeout_cancel_the_same_relative_backlog() {
    for late_ack in [false, true] {
        let (mut c, now) = multi_group();
        let mut id = 46_000;
        let mut next = || { id += 1; id };
        let first = semantic(&mut c, 1701, NavigationOutcome::AnimationStarted, (1, 0, false), (1, 1, true), now, &mut next);
        sent(&mut c, &first, now);
        let _ = semantic(&mut c, 1702, NavigationOutcome::AnimationStarted, (1, 1, false), (1, 2, true), now, &mut next);
        let op_a = first.native_actions.iter().find(|command| command.agent_id == "a").unwrap().operation_id;
        let expired = now + NATIVE_ACTION_CONFIRM_TIMEOUT;
        if late_ack {
            ack(&mut c, "a", 10, op_a, 1, 1, 2, expired, &mut next);
        } else {
            c.expire(expired);
        }
        assert!(!c.active().unwrap().native_actions.iter().any(|tracking| tracking.authority_agent == "a"));
        assert_eq!(
            c.active().unwrap().native_actions.iter().any(|tracking| tracking.authority_agent == "b"),
            late_ack,
            "late ACK expires only A; the tick also reaches B's identical deadline"
        );
        let navigation = &c.active().unwrap().participants["a"].native_navigation;
        assert!(navigation.requires_reconciliation);
        assert!(navigation.visual_phase_unknown);
        assert_eq!(navigation.last_outcome.as_deref(), Some("unconfirmed"));
        assert!(c.pump_native_actions(Some("a"), expired).native_actions.is_empty());
    }
}

#[test]
fn superseded_terminal_result_does_not_overwrite_newer_agent_projection() {
    let (mut c, now) = multi_group();
    let mut id = 47_000;
    let mut next = || { id += 1; id };
    let first = semantic(&mut c, 1801, NavigationOutcome::AnimationStarted, (1, 0, false), (1, 1, true), now, &mut next);
    sent(&mut c, &first, now);
    let _ = semantic(&mut c, 1802, NavigationOutcome::AnimationStarted, (1, 1, false), (1, 2, true), now, &mut next);
    let op_a = first.native_actions.iter().find(|command| command.agent_id == "a").unwrap().operation_id;
    c.active.as_mut().unwrap().participants.get_mut("a").unwrap().native_navigation.last_outcome = Some("newer_queued".into());
    ack(&mut c, "a", 10, op_a, 1, 1, 2, now, &mut next);
    let navigation = &c.active().unwrap().participants["a"].native_navigation;
    assert_eq!(navigation.last_outcome.as_deref(), Some("newer_queued"));
    assert_ne!(navigation.last_operation_id, Some(op_a));
    assert!(!navigation.visual_phase_unknown);
}

#[test]
fn skipped_agent_remains_in_navigation_result_and_state_is_bounded() {
    let (mut c, now) = multi_group();
    let mut id = 48_000;
    let mut next = || { id += 1; id };
    c.active.as_mut().unwrap().participants.get_mut("b").unwrap().native_action = false;
    let started = semantic(&mut c, 1901, NavigationOutcome::AnimationStarted, (1, 0, false), (1, 1, true), now, &mut next);
    sent(&mut c, &started, now);
    let op_a = started.native_actions.iter().find(|command| command.agent_id == "a").unwrap().operation_id;
    ack(&mut c, "a", 10, op_a, 1, 1, 2, now, &mut next);
    assert_eq!(
        c.active().unwrap().last_navigation.as_ref().unwrap().synchronization,
        NavigationSynchronization::RequiresReconciliation
    );
    assert_eq!(c.active().unwrap().participants["b"].native_navigation.last_outcome.as_deref(), Some("skipped"));
    assert!(c.active().unwrap().participants["b"].native_navigation.requires_reconciliation);
    let intent = c.active().unwrap().navigation_history.iter().find(|intent| intent.effect_id == 1901).unwrap().operation_id;
    assert_eq!(c.active().unwrap().native_intent_participants[&intent].len(), 3);
    for effect in 1902..(1902 + MAX_NAVIGATION_HISTORY as u64 + 4) {
        let _ = semantic(&mut c, effect, NavigationOutcome::AnimationCompleted, (1, 1, true), (1, 1, false), now, &mut next);
    }
    assert!(c.active().unwrap().native_intent_participants.len() <= MAX_NAVIGATION_HISTORY);
}


#[test]
fn offline_skipped_participant_requires_reconciliation_in_aggregate_result() {
    let (mut c, now) = multi_group();
    let mut id = 49_000;
    let mut next = || { id += 1; id };
    c.on_offline("b", 1);
    let started = semantic(&mut c, 1951, NavigationOutcome::AnimationStarted, (1, 0, false), (1, 1, true), now, &mut next);
    assert!(!started.native_actions.iter().any(|command| command.agent_id == "b"));
    let offline = &c.active().unwrap().participants["b"];
    assert!(!offline.online);
    assert!(offline.native_navigation.requires_reconciliation);
    assert_eq!(offline.native_navigation.last_outcome.as_deref(), Some("skipped"));
    assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(1));
    sent(&mut c, &started, now);
    let operation = started.native_actions.iter().find(|command| command.agent_id == "a").unwrap().operation_id;
    ack(&mut c, "a", 10, operation, 1, 1, 2, now, &mut next);
    assert_eq!(
        c.active().unwrap().last_navigation.as_ref().unwrap().synchronization,
        NavigationSynchronization::RequiresReconciliation
    );
}


#[test]
fn explicit_completion_does_not_launch_next_after_target_reached() {
    let (mut c, now) = multi_group();
    let mut id = 50_000;
    let mut next = || { id += 1; id };
    let started = semantic(&mut c, 2001, NavigationOutcome::AnimationStarted, (1, 0, false), (1, 1, true), now, &mut next);
    assert_eq!(started.native_actions.len(), 2);
    for command in &started.native_actions {
        let show_id = if command.agent_id == "a" { 10 } else { 20 };
        ack(&mut c, &command.agent_id, show_id, command.operation_id, 1, 1, 2, now, &mut next);
    }
    let completed = semantic(&mut c, 2002, NavigationOutcome::AnimationCompleted, (1, 1, true), (1, 1, false), now, &mut next);
    assert!(
        completed.native_actions.is_empty() && completed.commands.is_empty(),
        "достигнутый semantic target не запускает следующий Native effect: {:?}",
        c.active().unwrap().native_action_outcome,
    );
    assert_eq!(
        c.active().unwrap().last_navigation.as_ref().unwrap().synchronization,
        NavigationSynchronization::VisualPhaseUnknown
    );
    for agent in ["a", "b"] {
        let navigation = &c.active().unwrap().participants[agent].native_navigation;
        assert!(navigation.visual_phase_unknown);
        assert!(navigation.requires_reconciliation);
        assert_eq!(navigation.correction_attempts, 0);
    }
}

#[test]
fn previous_step_at_native_initial_boundary_is_confirmed_noop() {
    let (mut c, now) = multi_group();
    let mut id = 51_000;
    let mut next = || { id += 1; id };
    c.begin_local_navigation(2101, crate::playback::PlaybackNavAction::Previous, 7, now, &mut next)
        .unwrap();
    let plan = c.complete_local_navigation(
        local_outcome(
            2101,
            crate::playback::PlaybackNavAction::Previous,
            NavigationOutcome::PreviousStep,
            (1, 1, false),
            (1, 0, false),
        ),
        now,
        &mut next,
    ).unwrap();
    assert!(plan.native_actions.is_empty());
    assert!(plan.commands.is_empty());
    assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(1));
    for agent in ["a", "b"] {
        let navigation = &c.active().unwrap().participants[agent].native_navigation;
        assert!(!navigation.visual_phase_unknown);
        assert!(!navigation.requires_reconciliation);
        assert_eq!(navigation.last_outcome.as_deref(), Some("semantic_target_already_observed"));
    }
}

#[test]
fn previous_step_baseline_slide_mismatch_gets_absolute_recovery() {
    let (mut c, now) = multi_group();
    c.on_status("a", &status_click(10, 2, 0, 4, 0, 2), now);
    let mut id = 51_500;
    let mut next = || { id += 1; id };
    c.begin_local_navigation(2151, crate::playback::PlaybackNavAction::Previous, 7, now, &mut next)
        .unwrap();
    let plan = c.complete_local_navigation(
        local_outcome(
            2151,
            crate::playback::PlaybackNavAction::Previous,
            NavigationOutcome::PreviousStep,
            (1, 1, false),
            (1, 0, false),
        ),
        now,
        &mut next,
    ).unwrap();
    assert!(plan.native_actions.is_empty());
    assert_eq!(
        plan.commands.len(),
        1,
        "a={:?} outcome={:?}",
        c.active().unwrap().participants["a"],
        c.active().unwrap().native_action_outcome,
    );
    assert_eq!(plan.commands[0].agent_id, "a");
    assert_eq!(plan.commands[0].position, ShowPosition::Indexed(1));
    assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(1));
    assert!(c.active().unwrap().participants["a"].native_navigation.requires_reconciliation);
}

#[test]
fn native_unexpected_slide_gets_one_absolute_recovery_without_relative_replay() {
    let (mut c, now) = multi_group();
    for agent in ["a", "b"] {
        c.on_status(agent, &status_click(if agent == "a" { 10 } else { 20 }, 1, 1, 4, 0, 2), now);
        remember_semantic_click(c.active.as_mut().unwrap().participants.get_mut(agent).unwrap(), 1, 1, 1);
    }
    let mut id = 52_000;
    let mut next = || { id += 1; id };
    c.begin_local_navigation(2201, crate::playback::PlaybackNavAction::Next, 7, now, &mut next)
        .unwrap();
    let plan = c.complete_local_navigation(
        local_outcome(
            2201,
            crate::playback::PlaybackNavAction::Next,
            NavigationOutcome::AnimationStarted,
            (1, 1, false),
            (1, 2, true),
        ),
        now,
        &mut next,
    ).unwrap();
    assert_eq!(plan.native_actions.len(), 2);
    let operation = plan.native_actions.iter().find(|command| command.agent_id == "a").unwrap().operation_id;
    let recovery = ack(&mut c, "a", 10, operation, 2, 0, 3, now, &mut next);
    assert!(recovery.native_actions.is_empty());
    assert_eq!(recovery.commands.len(), 1);
    assert_eq!(recovery.commands[0].position, ShowPosition::Indexed(1));
    assert_eq!(recovery.commands[0].click_index, None);
    assert!(!recovery.commands[0].absolute_click);
    assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(1));
    assert!(c.active().unwrap().participants["a"].native_navigation.requires_reconciliation);
    let duplicate = ack(&mut c, "a", 10, operation, 2, 0, 4, now, &mut next);
    assert!(duplicate.commands.is_empty());
    assert!(duplicate.native_actions.is_empty());
}


#[test]
fn absolute_recovery_cancels_stale_step_correction() {
    let (mut c, now) = multi_group();
    let mut id = 60_000;
    let mut next = || { id += 1; id };
    let started = semantic(&mut c, 3001, NavigationOutcome::AnimationStarted, (1, 0, false), (1, 1, true), now, &mut next);
    sent(&mut c, &started, now);
    let operation = started.native_actions.iter().find(|command| command.agent_id == "a").unwrap().operation_id;
    ack(&mut c, "a", 10, operation, 1, 0, 2, now, &mut next);
    assert!(c.active().unwrap().native_actions.iter().any(|tracking| tracking.correction));

    let recovery = {
        let active = c.active.as_mut().unwrap();
        queue_absolute_slide_recovery(active, "a", 2, now, &mut next).unwrap()
    };
    assert!(c.active().unwrap().native_actions.iter().all(|tracking| {
        tracking.authority_agent != "a" || !tracking.correction
    }));
    ack(&mut c, "a", 10, recovery.operation_id, 1, 0, 3, now, &mut next);
    let pumped = c.pump_native_actions(Some("a"), now);
    assert!(pumped.native_actions.is_empty());
    assert!(c.active().unwrap().native_actions.iter().all(|tracking| tracking.authority_agent != "a"));
}

#[test]
fn manual_sync_uses_learned_absolute_click_only_for_diverged_agent() {
    let (mut c, now) = native_group();
    let mut id = 61_000;
    let mut next = || { id += 1; id };
    let started = semantic(&mut c, 3101, NavigationOutcome::AnimationStarted, (1, 0, false), (1, 1, true), now, &mut next);
    sent(&mut c, &started, now);
    for command in &started.native_actions {
        let show_id = if command.agent_id == "a" { 10 } else { 20 };
        ack(&mut c, &command.agent_id, show_id, command.operation_id, 1, 1, 2, now, &mut next);
    }
    c.active.as_mut().unwrap().last_navigation.as_mut().unwrap().after.animation_running = Some(false);
    {
        let participant = c.active.as_mut().unwrap().participants.get_mut("a").unwrap();
        participant.current_click = Some(0);
        participant.native_navigation.requires_reconciliation = true;
        participant.native_navigation.visual_phase_unknown = true;
    }
    let plan = c.synchronize(now, &mut next).unwrap();
    assert_eq!(plan.commands.len(), 1);
    assert_eq!(plan.commands[0].agent_id, "a");
    assert_eq!(plan.commands[0].click_index, Some(1));
    assert!(plan.commands[0].absolute_click);
    let duplicate = c.synchronize(now, &mut next).unwrap();
    assert!(duplicate.commands.is_empty());
    assert!(duplicate.native_actions.is_empty());

    let operation = plan.commands[0].operation_id;
    ack(&mut c, "a", 10, operation, 1, 1, 3, now, &mut next);
    c.restore_tick(now);
    assert_eq!(c.restore_result("a").unwrap().outcome, RestoreOutcome::Restored);
    assert_eq!(c.active().unwrap().participants["a"].semantic_clicks.get(&(1, 1)), Some(&1));
}

#[test]
fn manual_sync_without_mapping_is_unknown_and_never_guesses_next() {
    let (mut c, now) = native_group();
    let mut id = 62_000;
    let mut next = || { id += 1; id };
    {
        let active = c.active.as_mut().unwrap();
        active.local_ooxml = true;
        active.operator_observed = Some(PlaybackPosition { slide: Some(1), click: Some(2), click_count: Some(4) });
        active.last_navigation.as_mut().map(|navigation| {
            navigation.after.step = Some(2);
            navigation.after.animation_running = Some(false);
        });
    }
    let plan = c.synchronize(now, &mut next).unwrap();
    assert!(plan.commands.is_empty());
    assert!(plan.native_actions.is_empty());
    for agent in ["a", "b"] {
        assert_eq!(c.restore_result(agent).unwrap().outcome, RestoreOutcome::Unconfirmed);
        assert!(c.restore_result(agent).unwrap().detail.contains("UNKNOWN"));
    }
}

#[test]
fn completion_without_proven_baseline_is_withheld() {
    let (mut c, now) = multi_group();
    let mut id = 63_000;
    let mut next = || { id += 1; id };
    let plan = semantic(&mut c, 3201, NavigationOutcome::AnimationCompleted, (1, 2, true), (1, 2, false), now, &mut next);
    assert!(plan.native_actions.is_empty());
    assert!(plan.commands.is_empty());
    assert!(c.active().unwrap().native_actions.is_empty());
    for agent in ["a", "b"] {
        assert_eq!(c.active().unwrap().participants[agent].native_navigation.last_outcome.as_deref(), Some("stale_native_baseline"));
    }
}


#[test]
fn initial_completion_uses_zero_native_baseline_without_index_equivalence() {
    let (mut c, now) = multi_group();
    let mut id = 64_000;
    let mut next = || { id += 1; id };
    let plan = semantic(&mut c, 3301, NavigationOutcome::AnimationCompleted, (1, 1, true), (1, 1, false), now, &mut next);
    assert_eq!(plan.native_actions.len(), 2);
    assert!(plan.native_actions.iter().all(|command| command.action == presentator_fleet::protocol::NativeAction::Next));
    assert!(plan.commands.is_empty());
}


#[test]
fn semantic_next_at_native_last_click_is_withheld() {
    let (mut c, now) = multi_group();
    for agent in ["a", "b"] {
        let participant = c.active.as_mut().unwrap().participants.get_mut(agent).unwrap();
        participant.current_click = Some(4);
        participant.current_click_count = Some(4);
        remember_semantic_click(participant, 1, 4, 4);
    }
    let mut id = 65_000;
    let mut next = || { id += 1; id };
    let plan = semantic(
        &mut c,
        3401,
        NavigationOutcome::AnimationStarted,
        (1, 4, false),
        (1, 5, true),
        now,
        &mut next,
    );
    assert!(plan.native_actions.is_empty());
    assert!(plan.commands.is_empty());
    assert!(c.active().unwrap().native_actions.is_empty());
    for agent in ["a", "b"] {
        let participant = &c.active().unwrap().participants[agent];
        assert_eq!(participant.current_position, Some(ShowPosition::Indexed(1)));
        assert_eq!(participant.current_click, Some(4));
        assert!(participant.native_navigation.requires_reconciliation);
        assert_eq!(participant.native_navigation.last_outcome.as_deref(), Some("stale_native_baseline"));
    }
}

#[test]
fn proven_semantic_target_uses_absolute_click_instead_of_relative_next() {
    let (mut c, now) = multi_group();
    for agent in ["a", "b"] {
        let participant = c.active.as_mut().unwrap().participants.get_mut(agent).unwrap();
        participant.current_click = Some(1);
        remember_semantic_click(participant, 1, 1, 1);
        remember_semantic_click(participant, 1, 2, 2);
    }
    let mut id = 66_000;
    let mut next = || { id += 1; id };
    let plan = semantic(
        &mut c,
        3501,
        NavigationOutcome::AnimationStarted,
        (1, 1, false),
        (1, 2, true),
        now,
        &mut next,
    );
    assert!(plan.native_actions.is_empty());
    assert_eq!(plan.commands.len(), 2);
    assert!(plan.commands.iter().all(|command| {
        command.position == ShowPosition::Indexed(1)
            && command.click_index == Some(2)
            && command.absolute_click
    }));
    for command in &plan.commands {
        let show_id = if command.agent_id == "a" { 10 } else { 20 };
        ack(&mut c, &command.agent_id, show_id, command.operation_id, 1, 2, 10, now, &mut next);
    }
    for agent in ["a", "b"] {
        assert!(!c.active().unwrap().participants[agent].native_navigation.requires_reconciliation);
    }
}

#[test]
fn completed_semantic_target_does_not_launch_another_native_effect() {
    let (mut c, now) = multi_group();
    for agent in ["a", "b"] {
        let participant = c.active.as_mut().unwrap().participants.get_mut(agent).unwrap();
        participant.current_click = Some(1);
        remember_semantic_click(participant, 1, 1, 1);
    }
    let mut id = 67_000;
    let mut next = || { id += 1; id };
    let plan = semantic(
        &mut c,
        3601,
        NavigationOutcome::AnimationCompleted,
        (1, 1, true),
        (1, 1, false),
        now,
        &mut next,
    );
    assert!(plan.native_actions.is_empty());
    assert!(plan.commands.is_empty());
    for agent in ["a", "b"] {
        let navigation = &c.active().unwrap().participants[agent].native_navigation;
        assert!(navigation.requires_reconciliation);
        assert!(navigation.visual_phase_unknown);
    }
}

#[test]
fn previous_slide_uses_initial_native_phase() {
    let (mut c, now) = multi_group();
    {
        let active = c.active.as_mut().unwrap();
        active.target_slide = ShowPosition::Indexed(2);
        active.operator_observed = Some(PlaybackPosition {
            slide: Some(2),
            click: Some(0),
            click_count: Some(0),
        });
        for agent in ["a", "b"] {
            let participant = active.participants.get_mut(agent).unwrap();
            participant.current_position = Some(ShowPosition::Indexed(2));
            participant.current_click = Some(0);
            participant.current_click_count = Some(0);
        }
    }
    c.on_status("second_pse", &second_pse_status(30, 2, 0, 2), now);
    let mut id = 68_000;
    let mut next = || { id += 1; id };
    c.begin_local_navigation(3701, crate::playback::PlaybackNavAction::Previous, 7, now, &mut next)
        .unwrap();
    let plan = c.complete_local_navigation(
        local_outcome(
            3701,
            crate::playback::PlaybackNavAction::Previous,
            NavigationOutcome::SlideChanged,
            (2, 0, false),
            (1, 0, false),
        ),
        now,
        &mut next,
    ).unwrap();
    let native: Vec<_> = plan.commands.iter().filter(|command| command.agent_id != "second_pse").collect();
    assert_eq!(native.len(), 2);
    assert!(native.iter().all(|command| {
        command.position == ShowPosition::Indexed(1)
            && command.click_index == Some(0)
            && command.absolute_click
    }));
    assert!(plan.commands.iter().any(|command| {
        command.agent_id == "second_pse" && command.click_index.is_none()
    }));
}

#[test]
fn new_slide_waits_for_real_click_count_then_learns_unknown_mapping() {
    let (mut c, now) = multi_group();
    let mut id = 70_000;
    let mut next = || { id += 1; id };
    c.begin_local_navigation(7001, crate::playback::PlaybackNavAction::GoTo(2), 7, now, &mut next)
        .unwrap();
    let changed = c.complete_local_navigation(
        local_outcome(
            7001,
            crate::playback::PlaybackNavAction::GoTo(2),
            NavigationOutcome::SlideChanged,
            (1, 0, false),
            (2, 0, false),
        ),
        now,
        &mut next,
    ).unwrap();
    assert_eq!(changed.commands.len(), 3);
    for agent in ["a", "b"] {
        let command = changed.commands.iter().find(|command| command.agent_id == agent).unwrap();
        ack_with_count(
            &mut c,
            agent,
            if agent == "a" { 10 } else { 20 },
            command.operation_id,
            2,
            0,
            0,
            2,
            now,
            &mut next,
        );
        c.active.as_mut().unwrap().participants.get_mut(agent).unwrap().semantic_clicks.clear();
    }
    c.on_status("second_pse", &second_pse_status(30, 2, 0, 2), now);
    c.active.as_mut().unwrap().participants.remove("second_pse");

    let started = semantic(
        &mut c,
        7002,
        NavigationOutcome::AnimationStarted,
        (2, 0, false),
        (2, 1, true),
        now,
        &mut next,
    );
    assert!(started.native_actions.is_empty() && started.commands.is_empty());
    assert_eq!(c.active().unwrap().native_actions.len(), 2);
    for agent in ["a", "b"] {
        assert_eq!(
            c.active().unwrap().participants[agent].native_navigation.last_outcome.as_deref(),
            Some("native_click_count_pending")
        );
        c.on_status(
            agent,
            &status_click(if agent == "a" { 10 } else { 20 }, 2, 0, 2, 0, 3),
            now,
        );
    }

    let learning = c.pump_native_actions(None, now);
    assert_eq!(learning.native_actions.len(), 2);
    assert!(learning.native_actions.iter().all(|command| {
        command.action == presentator_fleet::protocol::NativeAction::Next
    }));
    sent(&mut c, &learning, now);
    for command in &learning.native_actions {
        ack_with_count(
            &mut c,
            &command.agent_id,
            if command.agent_id == "a" { 10 } else { 20 },
            command.operation_id,
            2,
            1,
            2,
            4,
            now,
            &mut next,
        );
    }
    for agent in ["a", "b"] {
        let participant = &c.active().unwrap().participants[agent];
        assert_eq!(participant.semantic_clicks.get(&(2, 1)), Some(&1));
        assert_eq!(
            participant.native_navigation.last_outcome.as_deref(),
            Some("animation_step_observed")
        );
    }
    assert_eq!(
        c.active().unwrap().last_navigation.as_ref().unwrap().synchronization,
        NavigationSynchronization::AnimationStepObserved
    );
}

#[test]
fn automatic_completion_learns_mapping_before_four_native_clicks() {
    let (mut c, now) = multi_group();
    let mut id = 71_000;
    let mut next = || { id += 1; id };
    let completion = semantic(
        &mut c,
        7101,
        NavigationOutcome::AnimationCompleted,
        (1, 1, true),
        (1, 1, false),
        now,
        &mut next,
    );
    assert_eq!(completion.native_actions.len(), 2);
    sent(&mut c, &completion, now);
    for command in &completion.native_actions {
        ack(
            &mut c,
            &command.agent_id,
            if command.agent_id == "a" { 10 } else { 20 },
            command.operation_id,
            1,
            1,
            2,
            now,
            &mut next,
        );
    }
    for agent in ["a", "b"] {
        assert_eq!(c.active().unwrap().participants[agent].semantic_clicks.get(&(1, 1)), Some(&1));
    }

    for (offset, before, after) in [(0, 1, 2), (1, 2, 3), (2, 3, 4)] {
        let started = semantic(
            &mut c,
            7110 + offset,
            NavigationOutcome::AnimationStarted,
            (1, before, false),
            (1, after, true),
            now,
            &mut next,
        );
        assert_eq!(started.native_actions.len(), 2);
        assert!(started.native_actions.iter().all(|command| {
            command.action == presentator_fleet::protocol::NativeAction::Next
        }));
        sent(&mut c, &started, now);
        for command in &started.native_actions {
            ack(
                &mut c,
                &command.agent_id,
                if command.agent_id == "a" { 10 } else { 20 },
                command.operation_id,
                1,
                after,
                10 + offset as u64,
                now,
                &mut next,
            );
        }
    }

    let beyond_last = semantic(
        &mut c,
        7120,
        NavigationOutcome::AnimationStarted,
        (1, 4, false),
        (1, 5, true),
        now,
        &mut next,
    );
    assert!(beyond_last.native_actions.is_empty() && beyond_last.commands.is_empty());
    assert!(c.active().unwrap().native_actions.is_empty());
    for agent in ["a", "b"] {
        assert_eq!(c.active().unwrap().participants[agent].current_click, Some(4));
        assert_eq!(
            c.active().unwrap().participants[agent].native_navigation.last_outcome.as_deref(),
            Some("stale_native_baseline")
        );
    }
}

#[test]
fn slow_next_previous_work_without_prelearned_mappings() {
    let (mut c, now) = multi_group();
    let mut id = 72_000;
    let mut next = || { id += 1; id };
    for (offset, before, after) in [(0, 0, 1), (1, 1, 2), (2, 2, 3)] {
        let plan = semantic(
            &mut c,
            7201 + offset,
            NavigationOutcome::AnimationStarted,
            (1, before, false),
            (1, after, true),
            now,
            &mut next,
        );
        assert_eq!(plan.native_actions.len(), 2);
        sent(&mut c, &plan, now);
        for command in &plan.native_actions {
            ack(
                &mut c,
                &command.agent_id,
                if command.agent_id == "a" { 10 } else { 20 },
                command.operation_id,
                1,
                after,
                2 + offset as u64,
                now,
                &mut next,
            );
        }
    }
    for agent in ["a", "b"] {
        c.active.as_mut().unwrap().participants.get_mut(agent).unwrap().semantic_clicks.clear();
    }
    let previous = previous_semantic(&mut c, 7210, (1, 3, false), (1, 2, false), now, &mut next);
    assert_eq!(previous.native_actions.len(), 2);
    assert!(previous.native_actions.iter().all(|command| {
        command.action == presentator_fleet::protocol::NativeAction::Previous
    }));
    sent(&mut c, &previous, now);
    for command in &previous.native_actions {
        ack(
            &mut c,
            &command.agent_id,
            if command.agent_id == "a" { 10 } else { 20 },
            command.operation_id,
            1,
            2,
            10,
            now,
            &mut next,
        );
    }
    for agent in ["a", "b"] {
        assert_eq!(c.active().unwrap().participants[agent].semantic_clicks.get(&(1, 2)), Some(&2));
        assert_eq!(c.active().unwrap().participants[agent].current_click, Some(2));
    }
}

#[test]
fn rapid_next_and_already_completed_native_effect_do_not_add_another_next() {
    let (mut c, now) = multi_group();
    let mut id = 73_000;
    let mut next = || { id += 1; id };
    let first = semantic(
        &mut c,
        7301,
        NavigationOutcome::AnimationStarted,
        (1, 0, false),
        (1, 1, true),
        now,
        &mut next,
    );
    sent(&mut c, &first, now);
    let second = semantic(
        &mut c,
        7302,
        NavigationOutcome::AnimationStarted,
        (1, 1, false),
        (1, 2, true),
        now,
        &mut next,
    );
    assert!(second.native_actions.is_empty());
    let first_a = first.native_actions.iter().find(|command| command.agent_id == "a").unwrap();
    ack(&mut c, "a", 10, first_a.operation_id, 1, 1, 2, now, &mut next);
    let dispatched = c.pump_native_actions(Some("a"), now);
    assert_eq!(dispatched.native_actions.len(), 1);
    sent(&mut c, &dispatched, now);
    ack(&mut c, "a", 10, dispatched.native_actions[0].operation_id, 1, 2, 3, now, &mut next);

    let completed = semantic(
        &mut c,
        7303,
        NavigationOutcome::AnimationCompleted,
        (1, 2, true),
        (1, 2, false),
        now,
        &mut next,
    );
    assert!(completed.native_actions.is_empty() && completed.commands.is_empty());
    assert!(c.active().unwrap().native_actions.iter().all(|tracking| tracking.authority_agent != "a"));
    assert_eq!(c.active().unwrap().participants["a"].current_click, Some(2));
}

#[test]
fn known_mapping_mismatch_is_still_withheld() {
    let (mut c, now) = multi_group();
    for agent in ["a", "b"] {
        let participant = c.active.as_mut().unwrap().participants.get_mut(agent).unwrap();
        participant.current_click = Some(2);
        remember_semantic_click(participant, 1, 1, 1);
    }
    let mut id = 74_000;
    let mut next = || { id += 1; id };
    let plan = semantic(
        &mut c,
        7401,
        NavigationOutcome::AnimationStarted,
        (1, 1, false),
        (1, 2, true),
        now,
        &mut next,
    );
    assert!(plan.native_actions.is_empty() && plan.commands.is_empty());
    assert!(c.active().unwrap().native_actions.is_empty());
    assert!(c.active().unwrap().native_action_history.iter().any(|terminal| {
        terminal.result == NativeActionResult::Cancelled
    }));
    for agent in ["a", "b"] {
        assert_eq!(
            c.active().unwrap().participants[agent].native_navigation.last_outcome.as_deref(),
            Some("stale_native_baseline")
        );
    }
}

#[test]
fn close_cancels_intent_waiting_for_native_click_count() {
    let (mut c, now) = multi_group();
    for agent in ["a", "b"] {
        c.on_status(
            agent,
            &status_click(if agent == "a" { 10 } else { 20 }, 1, 0, 0, 0, 2),
            now,
        );
    }
    let mut id = 75_000;
    let mut next = || { id += 1; id };
    let waiting = semantic(
        &mut c,
        7501,
        NavigationOutcome::AnimationStarted,
        (1, 0, false),
        (1, 1, true),
        now,
        &mut next,
    );
    assert!(waiting.native_actions.is_empty());
    assert_eq!(c.active().unwrap().native_actions.len(), 2);
    let close = c.close_active();
    assert_eq!(close.close.len(), 3);
    assert!(c.active().unwrap().native_actions.is_empty());
    assert!(c.active().unwrap().native_action_history.iter().any(|terminal| {
        terminal.result == NativeActionResult::Cancelled
    }));
    assert!(c.pump_native_actions(None, now).native_actions.is_empty());
}

#[test]
fn pse_animation_ack_uses_semantic_position_without_com_mapping() {
    let (mut c, now) = multi_group();
    {
        let participant = c.active.as_mut().unwrap().participants.get_mut("a").unwrap();
        participant.display_mode = DisplayMode::Pse;
        participant.actual_display_mode = Some(DisplayMode::Pse);
        participant.current_click = None;
        participant.current_click_count = None;
        participant.current_semantic_step = Some(0);
        participant.current_semantic_step_count = Some(2);
        participant.current_semantic_animation_running = Some(false);
    }
    let mut id = 76_000;
    let mut next = || { id += 1; id };
    let first = semantic(
        &mut c,
        7601,
        NavigationOutcome::AnimationStarted,
        (1, 0, false),
        (1, 1, true),
        now,
        &mut next,
    );
    assert_eq!(first.native_actions.len(), 2);
    sent(&mut c, &first, now);
    let command = first.native_actions.iter().find(|command| command.agent_id == "a").unwrap();
    let mut status = status_click(10, 1, 0, 2, command.operation_id, 2);
    status.display_mode = DisplayMode::Pse;
    status.click_index = None;
    status.click_count = None;
    status.semantic_step = Some(1);
    status.semantic_step_count = Some(2);
    status.semantic_animation_running = Some(true);
    c.on_status_reconciled("a", &status, now, &mut next);
    let participant = &c.active().unwrap().participants["a"];
    assert!(participant.semantic_clicks.is_empty());
    assert_eq!(participant.current_click, None);
    assert_eq!(participant.current_semantic_step, Some(1));
    assert!(!participant.native_navigation.requires_reconciliation);
    assert_eq!(
        c.active().unwrap().native_action_history.iter().find(|terminal| {
            terminal.tracking.operation_id == command.operation_id
        }).map(|terminal| terminal.result),
        Some(NativeActionResult::AnimationStepObserved)
    );
}

#[test]
fn pse_previous_zero_is_held_and_stale_before_gets_absolute_semantic_target() {
    let (mut c, now) = multi_group();
    {
        let participant = c.active.as_mut().unwrap().participants.get_mut("a").unwrap();
        participant.display_mode = DisplayMode::Pse;
        participant.actual_display_mode = Some(DisplayMode::Pse);
        participant.current_click = None;
        participant.current_click_count = None;
        participant.current_semantic_step = Some(0);
        participant.current_semantic_step_count = Some(4);
        participant.current_semantic_animation_running = Some(false);
    }
    let mut id = 77_000;
    let mut next = || { id += 1; id };
    let boundary = previous_semantic(&mut c, 7701, (1, 0, false), (1, 0, false), now, &mut next);
    assert!(boundary.native_actions.is_empty() && boundary.commands.is_empty());
    assert!(c.active().unwrap().native_actions.is_empty());

    let recovery = semantic(
        &mut c,
        7702,
        NavigationOutcome::AnimationStarted,
        (1, 1, false),
        (1, 2, true),
        now,
        &mut next,
    );
    assert!(recovery.native_actions.iter().all(|command| command.agent_id != "a"));
    let command = recovery.commands.iter().find(|command| command.agent_id == "a").unwrap();
    assert_eq!(command.position, ShowPosition::Indexed(1));
    assert_eq!(command.click_index, Some(2));
    assert!(!command.absolute_click, "PSE semantic step не является GoToClick Native");
}

#[test]
fn pse_trigger_with_unchanged_semantic_step_is_executed() {
    let (mut c, now) = multi_group();
    let participant = c.active.as_mut().unwrap().participants.get_mut("a").unwrap();
    participant.display_mode = DisplayMode::Pse;
    participant.actual_display_mode = Some(DisplayMode::Pse);
    participant.current_semantic_step = Some(0);
    participant.current_semantic_step_count = Some(1);
    participant.current_semantic_animation_running = Some(false);
    let trigger = presentator_core::interactive::TriggerIdentity {
        presentation_sha256: c.active().unwrap().material.sha256.clone(),
        slide_id: 256,
        slide_number: 1,
        shape_id: 3,
        sequence_id: 7,
        group_index: 0,
    };
    let mut id = 78_000;
    let plan = c.native_action(
        presentator_fleet::protocol::NativeAction::ActivateTrigger { trigger },
        now,
        &mut || { id += 1; id },
    ).unwrap();
    assert_eq!(plan.native_actions.iter().filter(|command| command.agent_id == "a").count(), 1);
}

#[test]
fn pse_chairman_assignment_does_not_request_native_transition() {
    let (mut c, now) = multi_group();
    let participant = c.active.as_mut().unwrap().participants.get_mut("a").unwrap();
    participant.display_mode = DisplayMode::Pse;
    participant.actual_display_mode = Some(DisplayMode::Pse);
    participant.chairman_control = true;
    participant.chairman_ack = true;
    participant.chairman_explicit_input = true;
    participant.interactive_next = true;
    participant.interactive_previous = true;
    c.begin_chairman_transfer("a", now).unwrap();
    let participant = &c.active().unwrap().participants["a"];
    assert_eq!(participant.display_mode, DisplayMode::Pse);
    assert!(participant.display_transition.is_none());
    let state = c.chairman_prepare_tick(now).unwrap().unwrap();
    c.on_chairman_authority_delivered("a", 1, &Some(state.clone()), &Ok(()), now);
    let confirmed = c.on_chairman_ack_reconciled_with_mode(
        "a",
        1,
        &presentator_fleet::protocol::ChairmanAuthorityAck {
            state: Some(state),
            applied: true,
            slide: Some(1),
            sequence: 0,
            error: None,
        },
        presentator_fleet::protocol::ChairmanInputMode::Explicit,
        now,
        &mut || 1,
    ).unwrap().0;
    assert!(confirmed);
    assert_eq!(c.validate_chairman(), None);
}

#[test]
fn forced_display_mode_precedes_preference_without_rewriting_scoped_choice() {
    let (mut c, _) = multi_group();
    c.set_next_display_mode("a", DisplayMode::Pse);
    assert_eq!(c.next_display_mode_for("a", DisplayMode::Native), DisplayMode::Pse);
    assert_eq!(c.next_display_mode_for("other", DisplayMode::Pse), DisplayMode::Pse);
    c.set_forced_display_mode(Some(DisplayMode::Pse));
    assert_eq!(c.next_display_mode_for("a", DisplayMode::Native), DisplayMode::Pse);
    c.set_forced_display_mode(Some(DisplayMode::Native));
    assert_eq!(c.next_display_mode_for("a", DisplayMode::Pse), DisplayMode::Native);
    c.set_forced_display_mode(None);
    assert_eq!(c.next_display_mode_for("a", DisplayMode::Native), DisplayMode::Pse);
    assert_eq!(c.next_display_mode_for("other", DisplayMode::Pse), DisplayMode::Pse);
}
