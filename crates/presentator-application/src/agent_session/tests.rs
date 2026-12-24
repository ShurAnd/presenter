use super::*;
use std::time::Duration;

#[test]
fn pending_operations_are_bounded_and_session_scoped() {
    let now = Instant::now();
    let mut session = AgentSession::new(
        ParticipantSeed {
            agent_id: "a".into(),
            session_id: 1,
            show_id: 10,
            slide_sync: true,
            chairman_control: false,
            chairman_ack: false,
        },
        DisplayMode::Pse,
    );
    for operation in 1..=MAX_PENDING_PRESENTATIONS_PER_AGENT as u64 {
        session
            .track_presentation(
                1,
                10,
                operation,
                PendingPresentationKind::Open,
                now + Duration::from_secs(1),
            )
            .unwrap();
    }
    assert!(session
        .track_presentation(
            1,
            10,
            100,
            PendingPresentationKind::Open,
            now + Duration::from_secs(1),
        )
        .is_err());
    assert_eq!(session.invalidate_stale_network_pending(2), 8);
    assert_eq!(session.pending_presentation_count(), 0);
}
