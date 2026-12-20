use super::*;

const MAX_PENDING_MEDIA_PER_AGENT: usize = 4;
const MEDIA_READINESS_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Clone, Debug)]
pub(crate) struct PendingMediaIntent {
    pub(crate) command: MediaGroupCommand,
    group_id: u64,
    engine_generation: EngineGeneration,
    authority_epoch: u64,
    display_mode: DisplayMode,
    deadline: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MediaEligibility {
    Ready,
    WaitingReadiness,
    Skip(&'static str),
}

impl ShowCoordinator {
    /// Управление одним встроенным медиаобъектом текущего слайда на всех
    /// подходящих Native-участниках. Назначение Chairman не отзывает права Operator.
    pub fn media_control(
        &mut self,
        slide: u32,
        shape_id: i32,
        control: MediaControl,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<NavigationPlan, String> {
        self.media_control_inner(
            slide,
            shape_id,
            control,
            None,
            None,
            Instant::now(),
            next_operation,
        )
    }

    pub fn media_control_scoped(
        &mut self,
        slide: u32,
        shape_id: i32,
        control: MediaControl,
        agent_id: Option<&str>,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<NavigationPlan, String> {
        self.media_control_inner(
            slide,
            shape_id,
            control,
            agent_id,
            None,
            Instant::now(),
            next_operation,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn media_control_inner(
        &mut self,
        slide: u32,
        shape_id: i32,
        control: MediaControl,
        target_agent_id: Option<&str>,
        media_identity: Option<presentator_core::interactive::MediaIdentity>,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<NavigationPlan, String> {
        let authority_epoch = self.authority_epoch;
        let active = self.active.as_mut().ok_or("нет активной группы показа")?;
        if active.kind != Some(MaterialKind::PowerPoint) {
            return Err("встроенное медиа доступно только для Native/PSE".into());
        }
        if active.closing {
            return Err("группа показа закрывается".into());
        }
        if active.target_slide.index() != Some(slide) {
            return Err("медиа относится не к текущему слайду".into());
        }
        let group_id = active.group_id;
        let engine_generation = active.local_engine_generation;
        let material_sha = active.material.sha256.clone();
        let material_size = active.material.size;
        let mut plan = NavigationPlan::default();
        let mut accepted = 0usize;
        let mut skipped = 0usize;
        for participant in active.participants.values_mut() {
            if target_agent_id.is_some_and(|target| participant.agent_id != target) {
                continue;
            }
            if control == MediaControl::Stop {
                let cancelled: Vec<u64> = participant
                    .pending_media
                    .iter()
                    .filter(|pending| {
                        pending.command.slide_number == slide
                            && pending.command.shape_id == shape_id
                    })
                    .map(|pending| pending.command.operation_id)
                    .collect();
                if !cancelled.is_empty() {
                    participant.pending_media.retain(|pending| {
                        pending.command.slide_number != slide
                            || pending.command.shape_id != shape_id
                    });
                    for operation in cancelled {
                        jlog!(
                            "[ShowCoordinator] MEDIA_PLAN agent={} operation={operation} route=cancelled reason=superseded_by_stop slide={slide} shape={shape_id}",
                            participant.agent_id
                        );
                    }
                }
            }
            let eligibility = media_eligibility(
                participant,
                slide,
                shape_id,
                control,
                &material_sha,
                material_size,
            );
            if let MediaEligibility::Skip(reason) = eligibility {
                skipped += 1;
                log_media_eligibility(participant, slide, shape_id, "skipped", reason);
                continue;
            }
            if participant.pending_media.len() >= MAX_PENDING_MEDIA_PER_AGENT {
                skipped += 1;
                log_media_eligibility(participant, slide, shape_id, "rejected", "pending_queue_full");
                continue;
            }
            let operation_id = next_operation();
            let command = MediaGroupCommand {
                agent_id: participant.agent_id.clone(),
                session_id: participant.session_id,
                show_id: participant.show_id,
                operation_id,
                presentation_sha256: material_sha.clone(),
                slide_number: slide,
                shape_id,
                control,
                media: media_identity.clone(),
            };
            jlog!(
                "[ShowCoordinator] MEDIA_INTENT agent={} operation={operation_id} group={group_id} session={} show={} generation={} authority={authority_epoch} slide={slide} shape={shape_id} control={control:?}",
                participant.agent_id,
                participant.session_id,
                participant.show_id,
                engine_generation.0,
            );
            log_media_eligibility(
                participant,
                slide,
                shape_id,
                if eligibility == MediaEligibility::Ready { "ready" } else { "waiting" },
                if eligibility == MediaEligibility::Ready { "confirmed" } else { "current_media_unknown" },
            );
            if eligibility == MediaEligibility::WaitingReadiness
                || !participant.pending_media.is_empty()
            {
                let reason = if participant.pending_media.is_empty() {
                    "media_readiness"
                } else {
                    "operation_order"
                };
                participant.pending_media.push_back(PendingMediaIntent {
                    command,
                    group_id,
                    engine_generation,
                    authority_epoch,
                    display_mode: participant.display_mode,
                    deadline: now + MEDIA_READINESS_TIMEOUT,
                });
                plan.media_pending += 1;
                jlog!(
                    "[ShowCoordinator] MEDIA_PLAN agent={} operation={operation_id} route=pending reason={reason} slide={slide} shape={shape_id} queue={}",
                    participant.agent_id,
                    participant.pending_media.len(),
                );
            } else {
                jlog!(
                    "[ShowCoordinator] MEDIA_PLAN agent={} operation={operation_id} route=dispatch reason=ready slide={slide} shape={shape_id}",
                    participant.agent_id,
                );
                plan.media.push(command);
            }
            accepted += 1;
        }
        if accepted == 0 {
            return Err(if skipped > 0 {
                "нет Native/PSE участников с подтверждённым медиаобъектом".into()
            } else {
                "медиаобъект не найден на текущем слайде".into()
            });
        }
        if skipped > 0 {
            plan.notice = Some(format!(
                "Управление медиа применено не ко всем участникам: пропущено {skipped}"
            ));
        }
        let mut ready = self.pump_pending_media(now);
        plan.media.append(&mut ready.media);
        plan.media_pending = self.pending_media_count();
        Ok(plan)
    }

    pub(crate) fn pending_media_count(&self) -> usize {
        self.active.as_ref().map_or(0, |active| {
            active
                .participants
                .values()
                .map(|participant| participant.pending_media.len())
                .sum()
        })
    }

    pub(crate) fn pump_pending_media(&mut self, now: Instant) -> NavigationPlan {
        let authority_epoch = self.authority_epoch;
        let mut plan = NavigationPlan::default();
        let Some(active) = self.active.as_mut() else {
            return plan;
        };
        let group_id = active.group_id;
        let engine_generation = active.local_engine_generation;
        let material_sha = active.material.sha256.clone();
        let material_size = active.material.size;
        let target_slide = active.target_slide.index();
        let closing = active.closing;
        for participant in active.participants.values_mut() {
            loop {
                let Some(pending) = participant.pending_media.front() else {
                    break;
                };
                let command = &pending.command;
                let invalid = if closing {
                    Some("show_closing")
                } else if pending.group_id != group_id {
                    Some("group_mismatch")
                } else if pending.engine_generation != engine_generation {
                    Some("engine_generation_mismatch")
                } else if pending.authority_epoch != authority_epoch {
                    Some("authority_changed")
                } else if pending.display_mode != participant.display_mode
                    || participant.actual_display_mode != Some(pending.display_mode)
                {
                    Some("display_mode_changed")
                } else if command.session_id != participant.session_id {
                    Some("session_changed")
                } else if command.show_id != participant.show_id {
                    Some("show_changed")
                } else if !command.presentation_sha256.eq_ignore_ascii_case(&material_sha) {
                    Some("material_changed")
                } else if target_slide != Some(command.slide_number) {
                    Some("slide_changed")
                } else if pending.command.media.as_ref().is_some_and(|identity| {
                    !identity.is_valid()
                        || identity.slide_number != command.slide_number
                        || u32::try_from(command.shape_id).ok() != Some(identity.shape_id)
                        || !identity
                            .presentation_sha256
                            .eq_ignore_ascii_case(&command.presentation_sha256)
                }) {
                    Some("media_identity_mismatch")
                } else {
                    None
                };
                let expired = now >= pending.deadline;
                if invalid.is_some() || expired {
                    let reason = invalid.unwrap_or("readiness_deadline");
                    let operation = command.operation_id;
                    let slide = command.slide_number;
                    let shape = command.shape_id;
                    jlog!(
                        "[ShowCoordinator] MEDIA_TARGET_ELIGIBILITY agent={} operation={operation} outcome=cancelled reason={reason} slide={slide} shape={shape}",
                        participant.agent_id,
                    );
                    participant.pending_media.pop_front();
                    participant.error = Some(match reason {
                        "readiness_deadline" => "медиаобъект не подтверждён до deadline; команда не отправлялась".into(),
                        "show_closing" | "slide_changed" | "superseded_by_stop" => {
                            "отложенная media-команда отменена до отправки".into()
                        }
                        _ => "отложенная media-команда отклонена по identity до отправки".into(),
                    });
                    continue;
                }
                match media_eligibility(
                    participant,
                    command.slide_number,
                    command.shape_id,
                    command.control,
                    &material_sha,
                    material_size,
                ) {
                    MediaEligibility::WaitingReadiness => break,
                    MediaEligibility::Skip(reason) => {
                        let operation = command.operation_id;
                        jlog!(
                            "[ShowCoordinator] MEDIA_TARGET_ELIGIBILITY agent={} operation={operation} outcome=cancelled reason={reason}",
                            participant.agent_id,
                        );
                        participant.pending_media.pop_front();
                        participant.error = Some(format!(
                            "отложенная media-команда отменена до отправки: {reason}"
                        ));
                        continue;
                    }
                    MediaEligibility::Ready => {
                        let pending = participant.pending_media.pop_front().expect("front checked");
                        jlog!(
                            "[ShowCoordinator] MEDIA_PLAN agent={} operation={} route=dispatch reason=media_ready deferred=true slide={} shape={}",
                            participant.agent_id,
                            pending.command.operation_id,
                            pending.command.slide_number,
                            pending.command.shape_id,
                        );
                        plan.media.push(pending.command);
                    }
                }
            }
        }
        plan.media_pending = active
            .participants
            .values()
            .map(|participant| participant.pending_media.len())
            .sum();
        plan
    }

    pub(super) fn cancel_pending_media(&mut self, reason: &'static str, agent_id: Option<&str>) {
        let Some(active) = self.active.as_mut() else {
            return;
        };
        for participant in active.participants.values_mut() {
            if agent_id.is_some_and(|agent_id| participant.agent_id != agent_id) {
                continue;
            }
            for pending in participant.pending_media.drain(..) {
                jlog!(
                    "[ShowCoordinator] MEDIA_PLAN agent={} operation={} route=cancelled reason={reason}",
                    participant.agent_id,
                    pending.command.operation_id,
                );
            }
        }
    }
}

fn media_eligibility(
    participant: &Participant,
    slide: u32,
    shape_id: i32,
    control: MediaControl,
    material_sha: &str,
    material_size: u64,
) -> MediaEligibility {
    let reason = if participant.agent_id == LOCAL_TARGET {
        return MediaEligibility::Skip("local_target");
    } else if !participant.online {
        "offline"
    } else if !matches!(participant.display_mode, DisplayMode::Native | DisplayMode::Pse) {
        return MediaEligibility::Skip("engine_unsupported");
    } else if participant.phase != PresentationPhase::Shown {
        "phase_not_shown"
    } else if participant.locally_closed {
        "locally_closed"
    } else if participant.actual_show_id != Some(participant.show_id) {
        "show_mismatch"
    } else if participant.current_position != Some(ShowPosition::Indexed(slide)) {
        "slide_mismatch"
    } else if !participant.actual_material.as_ref().is_some_and(|file| {
        file.sha256.eq_ignore_ascii_case(material_sha) && file.size == material_size
    }) {
        "material_mismatch"
    } else if !if matches!(control, MediaControl::Mute | MediaControl::Unmute) {
        participant.embedded_media_mute
    } else {
        participant.embedded_media
    } {
        "capability_unsupported"
    } else {
        return match participant.current_media.as_ref() {
            None => MediaEligibility::WaitingReadiness,
            Some(media) if media.iter().any(|item| item.shape_id == shape_id) => {
                MediaEligibility::Ready
            }
            Some(_) => MediaEligibility::Skip("media_not_found"),
        };
    };
    MediaEligibility::Skip(reason)
}

fn log_media_eligibility(
    participant: &Participant,
    slide: u32,
    shape_id: i32,
    outcome: &str,
    reason: &str,
) {
    jlog!(
        "[ShowCoordinator] MEDIA_TARGET_ELIGIBILITY agent={} session={} show={} actual_show={:?} phase={:?} position={:?} actual_material={} current_media={} display={:?} capability={} outcome={outcome} reason={reason} slide={slide} shape={shape_id}",
        participant.agent_id,
        participant.session_id,
        participant.show_id,
        participant.actual_show_id,
        participant.phase,
        participant.current_position,
        participant.actual_material.is_some(),
        participant.current_media.as_ref().map_or("unknown".to_string(), |media| format!("confirmed:{}", media.len())),
        participant.display_mode,
        participant.embedded_media,
    );
}
