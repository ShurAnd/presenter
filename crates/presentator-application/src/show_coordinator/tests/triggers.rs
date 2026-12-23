use super::*;

fn trigger() -> presentator_core::interactive::TriggerIdentity {
    presentator_core::interactive::TriggerIdentity {
        presentation_sha256: file().sha256,
        slide_id: 256,
        slide_number: 1,
        shape_id: 7,
        sequence_id: 20,
        group_index: 0,
    }
}

fn prepare(c: &mut ShowCoordinator, now: Instant, trigger_capability: bool) {
    c.update_native_action_capability("a", true);
    c.update_interactive_capabilities(
        "a",
        &presentator_fleet::protocol::AgentCapabilities {
            native_action: true,
            native_trigger: trigger_capability,
            ..Default::default()
        },
    );
    force_all_ready(c);
    c.on_status("a", &status_click(10, 1, 0, 0, 0, 1), now);
    let active = c.active.as_mut().unwrap();
    active.local_engine_phase = crate::playback::PlaybackPhase::Active;
    active.local_engine_generation = crate::playback::EngineGeneration(7);
    active.operator_observed = Some(crate::playback::PlaybackPosition {
        slide: Some(1),
        click: Some(0),
        click_count: Some(0),
    });
}

fn outcome(effect_id: u64, outcome: NavigationOutcome) -> LocalNavigationOutcome {
    let position = crate::playback::NavigationPosition {
        slide: Some(1),
        step: Some(0),
        step_count: Some(0),
        animation_running: Some(false),
    };
    LocalNavigationOutcome {
        effect_id,
        engine_generation: 7,
        group_id: 1,
        material_sha256: file().sha256,
        authority_epoch: 0,
        action: crate::playback::PlaybackNavAction::ActivateTrigger,
        observation: crate::playback::NavigationObservation {
            outcome,
            before: position,
            after: position,
            execution_ms: Some(1),
        },
    }
}

#[test]
fn trigger_started_dispatches_specific_native_action_once_and_observes_visual_change() {
    let mut c = coordinator(false);
    let now = Instant::now();
    prepare(&mut c, now, true);
    let mut id = 100;
    let mut next = || { id += 1; id };
    let intent = c.begin_operator_trigger(
        50,
        "activation-1".into(),
        trigger(),
        7,
        1,
        10,
        0,
        1,
        now,
        &mut next,
    ).unwrap();
    let plan = c.complete_local_navigation(outcome(50, NavigationOutcome::TriggerStarted), now, &mut next).unwrap();
    assert_eq!(plan.native_actions.len(), 1);
    assert!(plan.commands.is_empty());
    assert_eq!(plan.native_actions[0].action, presentator_fleet::protocol::NativeAction::ActivateTrigger { trigger: trigger() });
    assert_eq!(c.active().unwrap().last_navigation.as_ref().unwrap().outcome, NavigationOutcome::TriggerStarted);
    assert!(c.complete_local_navigation(outcome(50, NavigationOutcome::TriggerStarted), now, &mut next).unwrap().native_actions.is_empty());

    let operation = plan.native_actions[0].operation_id;
    let mut status = status_click(10, 1, 0, 0, operation, 2);
    status.trigger = Some(presentator_fleet::protocol::TriggerObservation {
        trigger: trigger(),
        visual_change: true,
    });
    c.on_status("a", &status, now);
    let active = c.active().unwrap();
    assert_eq!(active.native_action_history.back().unwrap().result, NativeActionResult::TriggerObserved);
    assert_eq!(active.last_navigation.as_ref().unwrap().operation_id, intent);
    assert_eq!(active.last_navigation.as_ref().unwrap().synchronization, NavigationSynchronization::AnimationStepObserved);
}

#[test]
fn trigger_without_semantic_step_delta_still_dispatches_native_action() {
    let mut c = coordinator(false);
    let now = Instant::now();
    prepare(&mut c, now, true);
    enable_animation(&mut c, &["a"]);
    c.update_absolute_click_capability("a", true);
    let mut id = 150;
    let mut next = || { id += 1; id };
    c.begin_operator_trigger(55, "activation-no-delta".into(), trigger(), 7, 1, 10, 0, 1, now, &mut next).unwrap();
    let mut outcome = outcome(55, NavigationOutcome::TriggerStarted);
    outcome.observation.before.step_count = Some(1);
    outcome.observation.after.step_count = Some(1);
    let plan = c.complete_local_navigation(outcome, now, &mut next).unwrap();
    assert_eq!(plan.native_actions.len(), 1);
    assert_eq!(
        plan.native_actions[0].action,
        presentator_fleet::protocol::NativeAction::ActivateTrigger { trigger: trigger() }
    );
}

#[test]
fn trigger_requires_executor_capability_current_source_and_real_observation() {
    let mut c = coordinator(false);
    let now = Instant::now();
    prepare(&mut c, now, false);
    let mut id = 200;
    let mut next = || { id += 1; id };
    c.begin_operator_trigger(60, "activation-2".into(), trigger(), 7, 1, 10, 0, 1, now, &mut next).unwrap();
    let plan = c.complete_local_navigation(outcome(60, NavigationOutcome::TriggerStarted), now, &mut next).unwrap();
    assert!(plan.native_actions.is_empty());
    assert!(plan.commands.iter().all(|command| command.click_index.is_none()));
    assert!(plan.notice.as_deref().is_some_and(|notice| notice.contains("trigger executor")));

    prepare(&mut c, now, true);
    let wrong_slide = presentator_core::interactive::TriggerIdentity {
        slide_number: 2,
        ..trigger()
    };
    assert!(c.begin_operator_trigger(61, "stale".into(), wrong_slide, 7, 1, 10, 0, 1, now, &mut next).is_err());

    c.begin_operator_trigger(62, "activation-3".into(), trigger(), 7, 1, 10, 0, 1, now, &mut next).unwrap();
    let plan = c.complete_local_navigation(outcome(62, NavigationOutcome::TriggerStarted), now, &mut next).unwrap();
    let operation = plan.native_actions[0].operation_id;
    let mut status = status_click(10, 1, 0, 0, operation, 3);
    status.trigger = Some(presentator_fleet::protocol::TriggerObservation {
        trigger: trigger(),
        visual_change: false,
    });
    c.on_status("a", &status, now);
    assert_eq!(c.active().unwrap().native_action_history.back().unwrap().result, NativeActionResult::VisualPhaseUnknown);
}

#[test]
fn trigger_accepts_current_participant_after_original_lease_member_is_removed() {
    let mut c = coordinator(true);
    let now = Instant::now();
    prepare(&mut c, now, false);
    let mut id = 300;
    let mut next = || { id += 1; id };
    c.active.as_mut().unwrap().participants.remove("a");
    c.begin_operator_trigger(70, "current-second_pse".into(), trigger(), 7, 1, 20, 0, 1, now, &mut next).unwrap();
    c.complete_local_navigation(outcome(70, NavigationOutcome::TriggerStarted), now, &mut next).unwrap();
    assert!(c.begin_operator_trigger(71, "removed-native".into(), trigger(), 7, 1, 10, 0, 1, now, &mut next).is_err());
    c.active.as_mut().unwrap().participants.remove("b");
    c.begin_operator_trigger(72, "local-only".into(), trigger(), 7, 1, 0, 0, 1, now, &mut next).unwrap();
}
