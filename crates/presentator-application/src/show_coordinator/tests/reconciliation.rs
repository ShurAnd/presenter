use super::*;
use crate::reconciliation::{ReconciliationDecision, MAX_AUTOMATIC_RECOVERY_ATTEMPTS};

fn ready() -> ShowCoordinator {
    let mut c = coordinator(false);
    c.authorize_session("a", 1);
    c.on_status("a", &status(10, 1, 0, 1), Instant::now());
    c
}

fn restart(c: &mut ShowCoordinator, now: Instant, next: &mut dyn FnMut() -> u64) {
    c.on_offline("a", 1);
    c.authorize_session("a", 2);
    let mut initial = idle_without_file(0, 0, 1);
    initial.session_id = 2;
    c.on_status_reconciled("a", &initial, now, next);
}

fn request(c: &ShowCoordinator) -> OpenCommand {
    c.recovery_requests().into_iter().find(|request| request.agent_id == "a").expect("recovery request")
}

fn decision(c: &ShowCoordinator, ready: bool) -> ReconciliationDecision {
    c.reconciliation_plan("a", ready, Instant::now()).expect("reconciliation plan").decision
}

fn open(c: &mut ShowCoordinator, now: Instant, next: &mut dyn FnMut() -> u64) -> NavigationPlan {
    let request = request(c);
    c.recover_open(&request, now, next)
}

#[test]
fn d01_identical_desired_and_confirmed_observed_have_no_commands() {
    let mut c = ready();
    let now = Instant::now();
    let mut next = || 100;
    assert_eq!(decision(&c, true), ReconciliationDecision::AlreadySynchronized);
    let plan = c.on_status_reconciled("a", &status(10, 1, 0, 1), now, &mut next);
    assert!(plan.open.is_empty() && plan.commands.is_empty() && plan.close.is_empty());
    assert!(c.recovery_requests().is_empty());
}

#[test]
fn d02_identical_observation_does_not_create_new_plan_action() {
    let mut c = ready();
    let now = Instant::now();
    let mut next = || 100;
    let first = c.reconciliation_plan("a", true, now).unwrap();
    c.on_status_reconciled("a", &status(10, 1, 0, 1), now, &mut next);
    let second = c.reconciliation_plan("a", true, now).unwrap();
    assert_eq!(first, second);
    assert_eq!(second.decision, ReconciliationDecision::AlreadySynchronized);
}

#[test]
fn d03_heartbeat_or_same_session_authorization_does_not_start_recovery() {
    let mut c = ready();
    let before = c.active().unwrap().intent_seq;
    c.authorize_session("a", 1);
    assert_eq!(c.active().unwrap().intent_seq, before);
    assert!(c.active().unwrap().participants["a"].recovery.is_none());
    assert_eq!(decision(&c, true), ReconciliationDecision::AlreadySynchronized);
}

#[test]
fn d04_state_seq_does_not_change_content_revision_or_retry_budget() {
    let mut c = ready();
    let now = Instant::now();
    let mut next = || 100;
    restart(&mut c, now, &mut next);
    {
        let participant = &mut c.active.as_mut().unwrap().participants.get_mut("a").unwrap();
        participant.recovery.as_mut().unwrap().open_attempts = 2;
    }
    let first = c.reconciliation_plan("a", true, now).unwrap();
    c.active.as_mut().unwrap().participants.get_mut("a").unwrap().state_seq = 99;
    let second = c.reconciliation_plan("a", true, now).unwrap();
    assert_eq!(first.observed_revision, second.observed_revision);
    assert_eq!(c.active().unwrap().participants["a"].recovery.as_ref().unwrap().open_attempts, 2);
}

#[test]
fn d05_new_desired_revision_is_bound_to_new_absolute_command() {
    let mut c = ready();
    let before = c.active().unwrap().intent_seq;
    let mut next = || 100;
    let plan = c.go_to(2, Instant::now(), &mut next).unwrap();
    assert_eq!(plan.commands.len(), 1);
    assert_eq!(plan.commands[0].position, ShowPosition::Indexed(2));
    let recovery = c.reconciliation_plan("a", true, Instant::now()).unwrap();
    assert!(recovery.identity.intent_revision > before);
    assert_eq!(recovery.decision, ReconciliationDecision::WaitForPendingOperation);
}

#[test]
fn d06_offline_agent_does_not_block_healthy_navigation() {
    let mut c = coordinator(true);
    let now = Instant::now();
    c.on_status("a", &status(10, 1, 0, 1), now);
    c.on_status("b", &status(20, 1, 0, 1), now);
    c.on_offline("a", 1);
    let mut next = || 100;
    let plan = c.go_to(2, now, &mut next).unwrap();
    assert_eq!(plan.commands.len(), 1);
    assert_eq!(plan.commands[0].agent_id, "b");
    assert_eq!(c.reconciliation_plan("a", true, now).unwrap().decision, ReconciliationDecision::WaitForConnection);
}

#[test]
fn d07_reconnect_with_correct_live_player_has_no_open_or_generation_change() {
    let mut c = ready();
    let now = Instant::now();
    c.on_offline("a", 1);
    c.authorize_session("a", 2);
    let mut resumed = status(10, 1, 0, 2);
    resumed.session_id = 2;
    let mut next = || 100;
    let plan = c.on_status_reconciled("a", &resumed, now, &mut next);
    assert!(plan.open.is_empty() && plan.commands.is_empty());
    assert_eq!(c.active().unwrap().participants["a"].show_id, 10);
    assert_eq!(decision(&c, true), ReconciliationDecision::AlreadySynchronized);
}

#[test]
fn d08_reconnect_after_agent_restart_waits_then_opens_current_material() {
    let mut c = ready();
    let now = Instant::now();
    let mut next = || 100;
    restart(&mut c, now, &mut next);
    assert_eq!(decision(&c, false), ReconciliationDecision::WaitForMaterial);
    assert_eq!(decision(&c, true), ReconciliationDecision::OpenMaterial);
    assert_eq!(open(&mut c, now, &mut next).open.len(), 1);
}

#[test]
fn d09_reconnect_with_stale_slide_uses_one_absolute_correction() {
    let mut c = ready();
    let now = Instant::now();
    c.on_offline("a", 1);
    c.authorize_session("a", 2);
    let mut resumed = status(10, 4, 0, 2);
    resumed.session_id = 2;
    let mut next = || 100;
    let plan = c.on_status_reconciled("a", &resumed, now, &mut next);
    assert!(plan.open.is_empty() && plan.native_actions.is_empty());
    assert_eq!(plan.commands.len(), 1);
    assert_eq!(plan.commands[0].position, ShowPosition::Indexed(1));
    assert!(c.on_status_reconciled("a", &resumed, now, &mut next).commands.is_empty());
}

#[test]
fn d10_material_change_during_reconnect_supersedes_old_target() {
    let mut c = ready();
    let now = Instant::now();
    c.on_offline("a", 1);
    c.start(2, other_file(), vec![ParticipantSeed { session_id: 1, show_id: 20, ..seed("a", 20) }]);
    c.on_offline("a", 1);
    c.authorize_session("a", 2);
    let mut old = status(10, 1, 0, 2);
    old.session_id = 2;
    let mut next = || 100;
    let closing = c.on_status_reconciled("a", &old, now, &mut next);
    assert_eq!(closing.close.len(), 1);
    assert!(closing.open.is_empty());
    let mut released = idle_without_file(10, closing.close[0].operation_id, 3);
    released.session_id = 2;
    c.on_status_reconciled("a", &released, now, &mut next);
    let opened = open(&mut c, now, &mut next);
    assert_eq!(opened.open.len(), 1);
    assert_eq!(opened.open[0].file, other_file());
    assert_eq!(opened.open[0].show_id, 20);
}

#[test]
fn d11_a_b_c_d_recovers_only_latest_intent() {
    let mut c = ready();
    let now = Instant::now();
    c.on_offline("a", 1);
    for (group, show, byte) in [(2, 20, 'b'), (3, 30, 'c'), (4, 40, 'd')] {
        let material = FileMeta { sha256: byte.to_string().repeat(64), size: group, name: format!("{byte}.pptx") };
        c.start(group, material, vec![ParticipantSeed { session_id: 1, show_id: show, ..seed("a", show) }]);
        c.on_offline("a", 1);
    }
    c.authorize_session("a", 2);
    let mut initial = idle_without_file(0, 0, 1);
    initial.session_id = 2;
    let mut next = || 100;
    c.on_status_reconciled("a", &initial, now, &mut next);
    let opened = open(&mut c, now, &mut next);
    assert_eq!(opened.open.len(), 1);
    assert_eq!(opened.open[0].show_id, 40);
    assert_eq!(opened.open[0].file.sha256, "d".repeat(64));
    assert!(c.retired().all(|retired| retired.participant.agent_id != "a"));
}

#[test]
fn d12_material_readiness_changes_wait_to_open_without_new_intent() {
    let mut c = ready();
    let now = Instant::now();
    let mut next = || 100;
    restart(&mut c, now, &mut next);
    let waiting = c.reconciliation_plan("a", false, now).unwrap();
    let ready = c.reconciliation_plan("a", true, now).unwrap();
    assert_eq!(waiting.decision, ReconciliationDecision::WaitForMaterial);
    assert_eq!(ready.decision, ReconciliationDecision::OpenMaterial);
    assert_eq!(waiting.identity.intent_revision, ready.identity.intent_revision);
}

#[test]
fn d13_duplicate_material_ready_cannot_duplicate_open() {
    let mut c = ready();
    let now = Instant::now();
    let mut id = 100;
    let mut next = || { id += 1; id };
    restart(&mut c, now, &mut next);
    let request = request(&c);
    assert_eq!(c.recover_open(&request, now, &mut next).open.len(), 1);
    assert!(c.recover_open(&request, now, &mut next).open.is_empty());
    assert_eq!(decision(&c, true), ReconciliationDecision::WaitForPendingOperation);
}

#[test]
fn d14_stale_session_open_is_rejected_before_dispatch() {
    let mut c = ready();
    let now = Instant::now();
    let mut next = || 100;
    restart(&mut c, now, &mut next);
    let stale = request(&c);
    c.authorize_session("a", 3);
    assert!(c.recover_open(&stale, now, &mut next).open.is_empty());
}

#[test]
fn d15_stale_show_open_is_rejected_before_dispatch() {
    let mut c = ready();
    let now = Instant::now();
    let mut next = || 100;
    restart(&mut c, now, &mut next);
    let stale = request(&c);
    c.start(2, other_file(), vec![ParticipantSeed { session_id: 2, show_id: 20, ..seed("a", 20) }]);
    assert!(c.recover_open(&stale, now, &mut next).open.is_empty());
}

#[test]
fn d16_stale_operation_error_does_not_finish_or_restart_current_open() {
    let mut c = ready();
    let now = Instant::now();
    let mut next = || 100;
    restart(&mut c, now, &mut next);
    let opened = open(&mut c, now, &mut next);
    let operation = opened.open[0].operation_id;
    c.on_recovery_open_error("a", 2, 10, operation + 1, "stale".into());
    let recovery = c.active().unwrap().participants["a"].recovery.as_ref().unwrap();
    assert_eq!(recovery.phase, RecoveryPhase::Opening);
    assert_eq!(recovery.operation_id, Some(operation));
    assert_eq!(recovery.open_attempts, 1);
}

#[test]
fn d17_recovery_wrong_material_is_diagnostic_not_successful_open() {
    let mut c = ready();
    let now = Instant::now();
    let mut next = || 100;
    restart(&mut c, now, &mut next);
    let opened = open(&mut c, now, &mut next);
    let operation = opened.open[0].operation_id;
    c.track_presentation("a", 2, 10, operation, PendingPresentationKind::Open, now + Duration::from_secs(120)).unwrap();
    let mut wrong = status(10, 1, operation, 2);
    wrong.session_id = 2;
    wrong.file = Some(other_file());
    let plan = c.on_status_reconciled("a", &wrong, now, &mut next);
    let participant = &c.active().unwrap().participants["a"];
    assert!(plan.open.is_empty() && plan.commands.is_empty());
    assert_eq!(participant.actual_material, Some(other_file()));
    assert_eq!(participant.recovery.as_ref().unwrap().phase, RecoveryPhase::Failed);
    assert!(!participant.matches_presentation(2, 10, operation), "terminal conflict отменяет сетевой pending без успешного Open");
    assert_ne!(decision(&c, true), ReconciliationDecision::AlreadySynchronized);
}

#[test]
fn d18_unconfirmed_retired_idle_preserves_resource_evidence() {
    let mut c = ready();
    c.start(2, other_file(), vec![seed("a", 20)]);
    let mut idle = idle_without_file(10, 0, 2);
    idle.file = Some(file());
    idle.confirmed = false;
    c.on_status("a", &idle, Instant::now());
    let retired = c.retired().find(|retired| retired.participant.show_id == 10).expect("retired evidence");
    assert_eq!(retired.participant.phase, PresentationPhase::Shown);
    assert_eq!(retired.participant.current_position, position(1));
}

#[test]
fn d19_legitimate_retired_idle_releases_only_matching_resource() {
    let mut c = ready();
    c.start(2, other_file(), vec![seed("a", 20)]);
    let mut idle = idle_without_file(10, 0, 2);
    idle.file = Some(file());
    c.on_status("a", &idle, Instant::now());
    assert!(c.retired().all(|retired| retired.participant.show_id != 10));
    assert_eq!(c.active().unwrap().participants["a"].show_id, 20);
}

#[test]
fn d20_pending_operation_guard_blocks_same_decision() {
    let mut c = ready();
    let now = Instant::now();
    let mut next = || 100;
    restart(&mut c, now, &mut next);
    let request = request(&c);
    let opened = c.recover_open(&request, now, &mut next);
    let operation = opened.open[0].operation_id;
    for _ in 0..10 {
        assert!(c.recover_open(&request, now, &mut next).open.is_empty());
    }
    assert_eq!(c.active().unwrap().participants["a"].recovery.as_ref().unwrap().operation_id, Some(operation));
}

#[test]
fn d21_timeout_backoff_and_bounded_retry_use_one_budget() {
    let mut c = ready();
    let now = Instant::now();
    let mut id = 100;
    let mut next = || { id += 1; id };
    restart(&mut c, now, &mut next);
    let first = open(&mut c, now, &mut next);
    let operation = first.open[0].operation_id;
    c.on_recovery_open_error("a", 2, 10, operation, "timeout".into());
    assert_eq!(decision(&c, true), ReconciliationDecision::WaitForRetry);
    assert!(open(&mut c, now, &mut next).open.is_empty());
    let second = open(&mut c, now + RECOVERY_RETRY_DELAY + Duration::from_millis(1), &mut next);
    assert_eq!(second.open.len(), 1);
    assert_eq!(c.active().unwrap().participants["a"].recovery.as_ref().unwrap().open_attempts, 2);
}

#[test]
fn d22_retry_exhaustion_is_terminal_and_stops_open_loop() {
    let mut c = ready();
    let now = Instant::now();
    let mut id = 100;
    let mut next = || { id += 1; id };
    restart(&mut c, now, &mut next);
    let mut stale = None;
    for attempt in 0..MAX_AUTOMATIC_RECOVERY_ATTEMPTS {
        let at = now + Duration::from_secs(u64::from(attempt) * 2);
        let request = request(&c);
        let opened = c.recover_open(&request, at, &mut next);
        stale = Some(request);
        assert_eq!(opened.open.len(), 1, "attempt={attempt}");
        c.on_recovery_open_error("a", 2, 10, opened.open[0].operation_id, "timeout".into());
    }
    assert_eq!(decision(&c, true), ReconciliationDecision::RecoveryFailed);
    assert!(c.recovery_requests().is_empty());
    assert!(c.recover_open(&stale.unwrap(), now + Duration::from_secs(20), &mut next).open.is_empty());
}

#[test]
fn d23_explicit_restore_after_failed_starts_one_new_budget() {
    let mut c = ready();
    let now = Instant::now();
    let mut id = 100;
    let mut next = || { id += 1; id };
    restart(&mut c, now, &mut next);
    let opened = open(&mut c, now, &mut next);
    c.on_recovery_open_error("a", 2, 10, opened.open[0].operation_id, "failed".into());
    {
        let recovery = &mut c.active.as_mut().unwrap().participants.get_mut("a").unwrap().recovery.as_mut().unwrap();
        recovery.open_attempts = MAX_AUTOMATIC_RECOVERY_ATTEMPTS;
        recovery.phase = RecoveryPhase::Failed;
        recovery.retry_at = None;
    }
    assert_eq!(decision(&c, true), ReconciliationDecision::RecoveryFailed);
    c.restore_agent_at("a", now, &mut next).unwrap();
    let restored = open(&mut c, now, &mut next);
    assert_eq!(restored.open.len(), 1);
    assert_eq!(c.active().unwrap().participants["a"].recovery.as_ref().unwrap().open_attempts, 1);
}

#[test]
fn d24_individual_force_reset_has_no_self_recovery() {
    let mut c = ready();
    c.force_reset_participant("a");
    c.authorize_session("a", 2);
    assert!(c.reconciliation_plan("a", true, Instant::now()).is_none());
    assert!(c.recovery_requests().iter().all(|request| request.agent_id != "a"));
}

#[test]
fn d25_group_force_reset_does_not_revive_old_group() {
    let mut c = ready();
    c.force_finish_active();
    assert!(c.active().is_none());
    let mut next = || 100;
    let late = c.on_status_reconciled("a", &status(10, 1, 0, 2), Instant::now(), &mut next);
    assert!(late.open.is_empty() && late.commands.is_empty());
    assert!(c.reconciliation_plan("a", true, Instant::now()).is_none());
}

#[test]
fn d26_excluded_agent_reconnect_and_observation_do_not_restore_participation() {
    let mut c = ready();
    c.exclude_participant("a");
    c.authorize_session("a", 2);
    let mut shown = status(10, 1, 0, 2);
    shown.session_id = 2;
    let mut next = || 100;
    let plan = c.on_status_reconciled("a", &shown, Instant::now(), &mut next);
    assert!(plan.open.is_empty());
    assert!(c.active().unwrap().participants.get("a").is_none());
    assert!(c.recovery_requests().iter().all(|request| request.agent_id != "a"));
}

#[test]
fn d27_explicit_participation_restore_uses_current_target_and_new_show() {
    let mut c = ready();
    c.exclude_participant("a");
    c.include_participant(ParticipantSeed { session_id: 2, show_id: 50, ..seed("a", 50) }, DisplayMode::Native, Instant::now()).unwrap();
    c.authorize_session("a", 2);
    let opened = open(&mut c, Instant::now(), &mut || 100);
    assert_eq!(opened.open.len(), 1);
    assert_eq!(opened.open[0].show_id, 50);
    assert_eq!(opened.open[0].file, file());
}

#[test]
fn d28_unknown_animation_is_unconfirmed_not_synchronized() {
    let mut c = ready();
    c.update_slide_animation_capability("a", true);
    c.active.as_mut().unwrap().local_ooxml = true;
    assert_eq!(decision(&c, true), ReconciliationDecision::Unconfirmed);
    assert_ne!(c.active().unwrap().participants["a"].state_in_group(c.active().unwrap()), SlideSyncState::Synchronized);
}

#[test]
fn d29_reconnect_does_not_replay_next_or_previous() {
    let mut c = ready();
    let now = Instant::now();
    let mut next = || 100;
    let navigation = c.next(now, &mut next).unwrap();
    let operation = navigation.commands[0].operation_id;
    c.on_status_reconciled("a", &status(10, 2, operation, 2), now, &mut next);
    c.on_offline("a", 1);
    c.authorize_session("a", 2);
    let mut resumed = status(10, 2, 0, 3);
    resumed.session_id = 2;
    let plan = c.on_status_reconciled("a", &resumed, now, &mut next);
    assert!(plan.commands.is_empty() && plan.native_actions.is_empty());
}

#[test]
fn d30_reconnect_does_not_replay_triggers_last_viewed_or_media() {
    let mut c = ready();
    let now = Instant::now();
    c.on_offline("a", 1);
    c.authorize_session("a", 2);
    let mut resumed = status_with_media(10, 1, Vec::new(), 2);
    resumed.session_id = 2;
    let mut next = || 100;
    let plan = c.on_status_reconciled("a", &resumed, now, &mut next);
    assert!(plan.native_actions.is_empty() && plan.media.is_empty() && plan.video.is_empty());
    assert!(plan.open.is_empty() && plan.commands.is_empty());
}

#[test]
fn d31_video_playhead_drift_has_no_auto_seek_or_restart() {
    let mut c = ShowCoordinator::default();
    c.start(1, video_file(), vec![seed("a", 10)]);
    let now = Instant::now();
    let mut next = || 100;
    c.on_status_reconciled("a", &video_status_op(10, presentator_fleet::protocol::VideoPhase::Playing, 1, 0, 1.0), now, &mut next);
    let before = c.reconciliation_plan("a", true, now).unwrap();
    let drift = c.on_status_reconciled("a", &video_status_op(10, presentator_fleet::protocol::VideoPhase::Playing, 2, 0, 8.0), now, &mut next);
    let after = c.reconciliation_plan("a", true, now).unwrap();
    assert_eq!(before.decision, ReconciliationDecision::AlreadySynchronized);
    assert_eq!(after.decision, ReconciliationDecision::AlreadySynchronized);
    assert!(drift.video.is_empty() && drift.open.is_empty());
}

#[test]
fn d32_display_mode_change_during_recovery_applies_to_current_open() {
    let mut c = ShowCoordinator::default();
    c.start_with_mode(1, file(), vec![seed("a", 10)], DisplayMode::Pse);
    c.authorize_session("a", 1);
    c.on_status("a", &second_pse_status(10, 1, 0, 1), Instant::now());
    let now = Instant::now();
    let mut next = || 100;
    restart(&mut c, now, &mut next);
    c.request_display_mode("a", DisplayMode::Native, now).unwrap();
    let opened = open(&mut c, now, &mut next);
    assert_eq!(opened.open.len(), 1);
    assert_eq!(opened.open[0].display_mode, DisplayMode::Native);
}

#[test]
fn d33_close_during_recovery_invalidates_pending_open() {
    let mut c = ready();
    let now = Instant::now();
    let mut next = || 100;
    restart(&mut c, now, &mut next);
    let stale = request(&c);
    c.close_active();
    assert!(c.recovery_requests().is_empty());
    assert!(c.recover_open(&stale, now, &mut next).open.is_empty());
}

#[test]
fn d34_connected_unresponsive_agent_waits_without_duplicate_open() {
    let mut c = ready();
    let now = Instant::now();
    let mut next = || 100;
    restart(&mut c, now, &mut next);
    assert_eq!(open(&mut c, now, &mut next).open.len(), 1);
    c.expire(now + Duration::from_secs(6));
    assert_eq!(decision(&c, true), ReconciliationDecision::WaitForPendingOperation);
    assert!(c.recovery_requests().is_empty());
}

#[test]
fn d35_healthy_participant_continues_while_peer_recovery_failed() {
    let mut c = coordinator(true);
    let now = Instant::now();
    c.on_status("a", &status(10, 1, 0, 1), now);
    c.on_status("b", &status(20, 1, 0, 1), now);
    restart(&mut c, now, &mut || 90);
    let opened = open(&mut c, now, &mut || 100);
    c.on_recovery_open_error("a", 2, 10, opened.open[0].operation_id, "failed".into());
    let mut next = || 200;
    let navigation = c.go_to(2, now, &mut next).unwrap();
    assert_eq!(navigation.commands.len(), 1);
    assert_eq!(navigation.commands[0].agent_id, "b");
    assert_eq!(c.active().unwrap().participants["b"].phase, PresentationPhase::Shown);
}

#[test]
fn d36_scale_1_3_10_24_50_has_zero_recovery_commands_when_synchronized() {
    for count in [1usize, 3, 10, 24, 50] {
        let mut c = ShowCoordinator::default();
        let seeds = (0..count).map(|index| seed(&format!("a{index}"), 10 + index as u64)).collect();
        c.start(1, file(), seeds);
        let now = Instant::now();
        let mut next = || 100;
        let mut decisions = 0;
        let mut commands = 0;
        for index in 0..count {
            let agent = format!("a{index}");
            let plan = c.on_status_reconciled(&agent, &status(10 + index as u64, 1, 0, 1), now, &mut next);
            commands += plan.open.len() + plan.commands.len() + plan.close.len();
            let reconciliation = c.reconciliation_plan(&agent, true, now).unwrap();
            assert_eq!(reconciliation.decision, ReconciliationDecision::AlreadySynchronized, "count={count} agent={agent}");
            decisions += 1;
        }
        assert_eq!(decisions, count);
        assert_eq!(commands, 0, "count={count}");
        assert!(c.recovery_requests().is_empty(), "count={count}");
    }
}
