use super::*;

fn chairman_legacy_seed(id: &str, show_id: u64) -> ParticipantSeed {
    ParticipantSeed {
        agent_id: id.into(),
        session_id: 1,
        show_id,
        slide_sync: true,
        chairman_control: true,
        raster_show: true,
        chairman_ack: false,
    }
}

    #[test]
    fn group_raster_pdf_and_chairman_keep_expected_availability() {
        // Смешанная группа: Native-анимации ведут кнопки, Raster не мешает.
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        let modes = BTreeMap::from([
            ("a".to_string(), DisplayMode::Native),
            ("b".to_string(), DisplayMode::Raster)
        ]);
        c.start_with_modes(1, file(), vec![seed("a", 10), seed("b", 20)], &modes);
        enable_animation(&mut c, &["a"]);
        let mut native = status_click(10, 1, 0, 2, 0, 1);
        native.total_slides = Some(1);
        c.on_status("a", &native, now);
        c.on_status("b", &raster_status(20, 1, 0, 1), now);
        assert_eq!(
            c.navigation_availability(),
            NavigationAvailability { prev: false, next: true }
        );
        let mut done = status_click(10, 1, 2, 2, 0, 2);
        done.total_slides = Some(1);
        c.on_status("a", &done, now);
        assert_eq!(
            c.navigation_availability(),
            NavigationAvailability { prev: true, next: false }
        );

        // Raster без Native: обычные границы слайдов.
        let mut c = ShowCoordinator::default();
        let raster_modes = BTreeMap::from([("a".to_string(), DisplayMode::Raster)]);
        c.start_with_modes(1, file(), vec![seed("a", 10)], &raster_modes);
        let mut first = raster_status(10, 1, 0, 1);
        first.total_slides = Some(3);
        c.on_status("a", &first, now);
        assert_eq!(
            c.navigation_availability(),
            NavigationAvailability { prev: false, next: true }
        );
        let mut id = 6900;
        let mut next = || {
            id += 1;
            id
        };
        c.go_to(3, now, &mut next).unwrap();
        let mut last = raster_status(10, 3, 0, 2);
        last.total_slides = Some(3);
        c.on_status("a", &last, now);
        assert_eq!(
            c.navigation_availability(),
            NavigationAvailability { prev: true, next: false }
        );

        // PDF: обычные границы страниц.
        let mut c = ShowCoordinator::default();
        let pdf = FileMeta { name: "deck.pdf".into(), ..file() };
        c.start(1, pdf, vec![seed("a", 10)]);
        let mut first = status(10, 1, 0, 1);
        first.total_slides = Some(3);
        c.on_status("a", &first, now);
        assert_eq!(
            c.navigation_availability(),
            NavigationAvailability { prev: false, next: true }
        );
        let mut id = 6950;
        let mut next = || {
            id += 1;
            id
        };
        c.go_to(3, now, &mut next).unwrap();
        let mut last = status(10, 3, 0, 2);
        last.total_slides = Some(3);
        c.on_status("a", &last, now);
        assert_eq!(
            c.navigation_availability(),
            NavigationAvailability { prev: true, next: false }
        );

        // Назначение добавляет второй источник навигации и не блокирует оператора.
        let (mut chairman, now) = chairman_group();
        let epoch = complete_assignment(&mut chairman, "a", now).unwrap();
        assert_eq!(
            chairman.navigation_availability(),
            NavigationAvailability { prev: false, next: true }
        );
        let mut id = 6990;
        let plan = chairman.go_to(2, now, &mut || { id += 1; id }).unwrap();
        assert!(plan.commands.iter().any(|command| command.agent_id == "a"));
        assert!(plan.commands.iter().any(|command| command.agent_id == "b"));
        assert_eq!(chairman.control_source(), ControlSource::Chairman("a".into()));
        assert_eq!(chairman.chairman_state_for_agent("a").unwrap().authority_epoch, epoch);
    }

    #[test]
    fn chairman_assignment_does_not_switch_other_participants() {
        let mut c = ShowCoordinator::default();
        c.start_with_modes(
            1,
            file(),
            vec![chairman_seed("a", 10), seed("b", 20)],
            &BTreeMap::from([
                ("a".to_string(), DisplayMode::Native),
                ("b".to_string(), DisplayMode::Native),
            ])
        );
        c.authorize_session("a", 1);
        c.authorize_session("b", 1);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &status(20, 1, 0, 1), now);
        complete_assignment(&mut c, "a", now).unwrap();
        assert_eq!(c.control_source(), ControlSource::Chairman("a".into()));
        assert_eq!(
            c.active().unwrap().participants["b"].display_mode,
            DisplayMode::Native,
            "назначение председателя сохраняет Native остальных"
        );
    }

    #[test]
    fn chairman_switch_a_to_b_does_not_restart_third_participant() {
        let mut c = ShowCoordinator::default();
        c.start_with_modes(
            1,
            file(),
            vec![
                chairman_seed("a", 10),
                chairman_seed("b", 20),
                seed("c", 30),
            ],
            &BTreeMap::from([
                ("a".to_string(), DisplayMode::Native),
                ("b".to_string(), DisplayMode::Raster),
                ("c".to_string(), DisplayMode::Raster),
            ])
        );
        c.authorize_session("a", 1);
        c.authorize_session("b", 1);
        c.authorize_session("c", 1);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &raster_status(20, 1, 0, 1), now);
        c.on_status("c", &raster_status(30, 1, 0, 1), now);
        complete_assignment(&mut c, "a", now).unwrap();
        let c_show = c.active().unwrap().participants["c"].show_id;
        assert!(c.begin_chairman_transfer("b", now).unwrap());
        assert_eq!(c.control_source(), ControlSource::Operator);
        assert_eq!(c.active().unwrap().participants["a"].display_mode, DisplayMode::Native);
        assert_eq!(c.active().unwrap().participants["b"].display_mode, DisplayMode::Native);
        assert!(
            c.active().unwrap().participants["a"].display_transition.is_none(),
            "бывший председатель остаётся Native без переключения"
        );
        assert!(c.active().unwrap().participants["b"].display_transition.is_some());
        assert!(c.active().unwrap().participants["c"].display_transition.is_none());
        assert_eq!(c.active().unwrap().participants["c"].show_id, c_show);
        complete_assignment(&mut c, "b", now).unwrap();
        assert_eq!(c.control_source(), ControlSource::Chairman("b".into()));
        assert_eq!(c.active().unwrap().participants["c"].show_id, c_show);
    }

    #[test]
    fn chairman_target_change_during_preparation_uses_latest() {
        let (mut c, now) = chairman_group();
        let mut next_id = 5000;
        let mut next = || {
            next_id += 1;
            next_id
        };
        assert!(c.begin_chairman_transfer("a", now).unwrap());
        c.go_to(5, now, &mut next).unwrap();
        force_all_ready(&mut c);
        complete_assignment(&mut c, "a", now).unwrap();
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(5));
        let epoch = c.chairman_state_for_agent("a").unwrap().authority_epoch;
        let mut id = 5000;
        let mut next = || {
            id += 1;
            id
        };
        let plan = c
            .on_chairman_navigation("a", 1, &chairman_event(epoch, 1, 10), now, &mut next)
            .unwrap();
        assert_eq!(plan.commands[0].position, 10);
    }

    #[test]
    fn chairman_fast_a_b_c_uses_last_intent_and_ignores_stale_ack() {
        let mut c = ShowCoordinator::default();
        c.start_with_modes(
            1,
            file(),
            vec![
                chairman_seed("a", 10),
                chairman_seed("b", 20),
                chairman_seed("c", 30),
            ],
            &BTreeMap::from([
                ("a".to_string(), DisplayMode::Native),
                ("b".to_string(), DisplayMode::Raster),
                ("c".to_string(), DisplayMode::Raster),
            ])
        );
        for id in ["a", "b", "c"] {
            c.authorize_session(id, 1);
        }
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &raster_status(20, 1, 0, 1), now);
        c.on_status("c", &raster_status(30, 1, 0, 1), now);
        complete_assignment(&mut c, "a", now).unwrap();
        assert!(c.begin_chairman_transfer("b", now).unwrap());
        force_all_ready(&mut c);
        let b_state = c.chairman_prepare_tick(now).unwrap().expect("b authority");
        assert!(c.begin_chairman_transfer("c", now).unwrap());
        assert_eq!(c.chairman_transfer().unwrap().candidate, "c");
        force_all_ready(&mut c);
        let c_state = c.chairman_prepare_tick(now).unwrap().expect("c authority");
        assert!(c_state.authority_epoch > b_state.authority_epoch);
        let stale = ChairmanAuthorityAck {
            state: Some(b_state),
            applied: true,
            slide: Some(1),
            sequence: 0,
            error: None
        };
        assert!(!c.on_chairman_ack("b", 1, &stale, now).unwrap());
        assert_eq!(c.control_source(), ControlSource::Operator);
        complete_assignment(&mut c, "c", now).unwrap();
        assert_eq!(c.control_source(), ControlSource::Chairman("c".into()));
    }

    #[test]
    fn chairman_delivery_failures_are_bounded() {
        let (mut c, now) = chairman_group();
        assert!(c.begin_chairman_transfer("a", now).unwrap());
        force_all_ready(&mut c);
        let state = c.chairman_prepare_tick(now).unwrap().unwrap();
        for _ in 0..3 {
            c.on_chairman_authority_delivered(
                "a",
                1,
                &Some(state.clone()),
                &Err("очередь заполнена".into()),
                now
            );
        }
        assert_eq!(c.control_source(), ControlSource::Operator);
        assert_eq!(
            c.chairman_transfer().unwrap().phase,
            ChairmanTransferPhase::Failed
        );
        assert!(c.chairman_transfer().unwrap().error.is_some());
        // Повторная попытка явно начинает новую подготовку.
        assert!(c.begin_chairman_transfer("a", now).unwrap());
        assert_eq!(
            c.chairman_transfer().unwrap().phase,
            ChairmanTransferPhase::Preparing
        );
    }

    #[test]
    fn chairman_ack_timeout_issues_new_epoch_and_ignores_old_ack() {
        let (mut c, now) = chairman_group();
        assert!(c.begin_chairman_transfer("a", now).unwrap());
        force_all_ready(&mut c);
        let first = c.chairman_prepare_tick(now).unwrap().unwrap();
        let later = now + CHAIRMAN_AUTHORITY_TIMEOUT + Duration::from_millis(1);
        assert!(c.chairman_prepare_tick(later).unwrap().is_none());
        let retry = later + CHAIRMAN_RETRY_DELAY + Duration::from_millis(1);
        let second = c.chairman_prepare_tick(retry).unwrap().unwrap();
        assert!(second.authority_epoch > first.authority_epoch);
        let old_ack = ChairmanAuthorityAck {
            state: Some(first),
            applied: true,
            slide: Some(1),
            sequence: 0,
            error: None
        };
        assert!(!c.on_chairman_ack("a", 1, &old_ack, retry).unwrap());
        assert_eq!(c.control_source(), ControlSource::Operator);
        let new_ack = ChairmanAuthorityAck {
            state: Some(second),
            applied: true,
            slide: Some(1),
            sequence: 0,
            error: None
        };
        assert!(c.on_chairman_ack("a", 1, &new_ack, retry).unwrap());
        assert_eq!(c.control_source(), ControlSource::Chairman("a".into()));
    }

    #[test]
    fn chairman_pptx_replacement_preserves_device_with_new_epoch() {
        let (mut c, now) = chairman_group();
        let old_epoch = complete_assignment(&mut c, "a", now).unwrap();
        let modes = BTreeMap::from([
            ("a".to_string(), DisplayMode::Native),
            ("b".to_string(), DisplayMode::Raster),
        ]);
        let plan = c.start_with_modes(
            2,
            other_file(),
            vec![chairman_seed("a", 30), seed("b", 40)],
            &modes
        );
        assert!(plan.close.is_empty());
        assert_eq!(c.control_source(), ControlSource::Operator);
        assert_eq!(c.chairman_appointment(), Some("a"));
        assert_eq!(c.active().unwrap().material, other_file());
        assert_eq!(
            c.active().unwrap().participants["a"].display_mode,
            DisplayMode::Native
        );
        assert_eq!(
            c.active().unwrap().participants["b"].display_mode,
            DisplayMode::Raster
        );
        assert!(c.chairman_transfer().is_some());
        let new_epoch = complete_assignment(&mut c, "a", now).unwrap();
        assert!(new_epoch > old_epoch, "новый материал получает новое поколение");
        assert_eq!(c.control_source(), ControlSource::Chairman("a".into()));
    }

    #[test]
    fn chairman_close_during_transfer_clears_everything() {
        let (mut c, now) = chairman_group();
        assert!(c.begin_chairman_transfer("a", now).unwrap());
        c.close_active();
        assert!(c.chairman_transfer().is_none());
        assert!(c.chairman_appointment().is_none());
        assert_eq!(c.control_source(), ControlSource::Operator);
        assert!(c.active().unwrap().closing);
    }

    #[test]
    fn chairman_legacy_chairman_without_ack_activates_after_delivery() {
        let mut c = ShowCoordinator::default();
        c.start_with_modes(
            1,
            file(),
            vec![chairman_legacy_seed("a", 10), seed("b", 20)],
            &BTreeMap::from([
                ("a".to_string(), DisplayMode::Native),
                ("b".to_string(), DisplayMode::Raster),
            ])
        );
        c.authorize_session("a", 1);
        c.authorize_session("b", 1);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &raster_status(20, 1, 0, 1), now);
        assert!(c.begin_chairman_transfer("a", now).unwrap());
        force_all_ready(&mut c);
        let state = c.chairman_prepare_tick(now).unwrap().unwrap();
        assert!(!c.chairman_transfer().unwrap().requires_ack);
        c.on_chairman_authority_delivered("a", 1, &Some(state), &Ok(()), now);
        assert!(c.chairman_prepare_tick(now).unwrap().is_none());
        assert_eq!(c.control_source(), ControlSource::Chairman("a".into()));
    }

    #[test]
    fn chairman_navigation_does_not_clear_pending_controller_command() {
        let (mut c, now) = chairman_group();
        complete_assignment(&mut c, "a", now).unwrap();
        let epoch = c.chairman_state_for_agent("a").unwrap().authority_epoch;
        {
            let participant = c.active.as_mut().unwrap().participants.get_mut("a").unwrap();
            participant.pending = Some(PendingSlide {
                operation_id: 777,
                target_slide: 5,
                target_click: None,
                absolute_click: false,
                sent: true,
                accepted: false,
                deadline: now + SLIDE_CONFIRM_TIMEOUT,
                error: None,
                force: true
            });
            participant.inflight = Some((777, 5));
        }
        let mut id = 6000;
        let mut next = || { id += 1; id };
        let mut stale = chairman_event(epoch, 1, 6);
        stale.goto_operation_id = 0;
        let plan = c
            .on_chairman_navigation("a", 1, &stale, now, &mut next)
            .unwrap();
        assert!(plan.commands.is_empty());
        let participant = &c.active().unwrap().participants["a"];
        assert!(participant.pending.is_some());
        assert!(participant.inflight.is_some());
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(1));
        // Событие, наблюдённое уже после завершения GoTo Controller, является
        // самостоятельным переходом и освобождает операцию.
        let mut after_goto = chairman_event(epoch, 2, 6);
        after_goto.goto_operation_id = 777;
        let plan = c
            .on_chairman_navigation("a", 1, &after_goto, now, &mut next)
            .unwrap();
        assert_eq!(plan.commands[0].position, 6);
        let participant = &c.active().unwrap().participants["a"];
        assert!(participant.pending.is_none());
        assert!(participant.inflight.is_none());
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(6));
    }

    #[test]
    fn chairman_invalid_ack_does_not_activate_or_change_target() {
        let (mut c, now) = chairman_group();
        assert!(c.begin_chairman_transfer("a", now).unwrap());
        force_all_ready(&mut c);
        let state = c.chairman_prepare_tick(now).unwrap().unwrap();
        let before = c.active().unwrap().target_slide;
        c.active.as_mut().unwrap().total_slides = Some(5);
        let out_of_range = ChairmanAuthorityAck {
            state: Some(state.clone()),
            applied: true,
            slide: Some(99),
            sequence: 0,
            error: None
        };
        assert!(c.on_chairman_ack("a", 1, &out_of_range, now).is_err());
        assert_eq!(c.control_source(), ControlSource::Operator);
        assert_eq!(c.active().unwrap().target_slide, before);
        let wrong_session = ChairmanAuthorityAck {
            state: Some(state),
            applied: true,
            slide: Some(1),
            sequence: 0,
            error: None
        };
        assert!(!c.on_chairman_ack("a", 2, &wrong_session, now).unwrap());
        assert_eq!(c.control_source(), ControlSource::Operator);
        assert_eq!(c.active().unwrap().target_slide, before);
    }

    #[test]
    fn chairman_ack_position_change_without_operator_intent_is_adopted() {
        let (mut c, now) = chairman_group();
        assert!(c.begin_chairman_transfer("a", now).unwrap());
        force_all_ready(&mut c);
        let state = c.chairman_prepare_tick(now).unwrap().unwrap();
        // Председатель успел перейти на слайд 4 после проверки готовности,
        // но до применения полномочий; цель оператора не менялась.
        let ack = ChairmanAuthorityAck {
            state: Some(state),
            applied: true,
            slide: Some(4),
            sequence: 0,
            error: None
        };
        let mut id = 7000;
        let mut next = || { id += 1; id };
        let (active, plan) = c
            .on_chairman_ack_reconciled("a", 1, &ack, now, &mut next)
            .unwrap();
        assert!(active);
        assert_eq!(c.control_source(), ControlSource::Chairman("a".into()));
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(4));
        assert!(plan.commands.iter().all(|command| command.agent_id == "b"));
        assert_eq!(plan.commands[0].position, 4);
    }

    #[test]
    fn chairman_operator_target_change_during_ack_reissues_authority() {
        let (mut c, now) = chairman_group();
        assert!(c.begin_chairman_transfer("a", now).unwrap());
        force_all_ready(&mut c);
        let first = c.chairman_prepare_tick(now).unwrap().unwrap();
        let mut id = 7100;
        let mut next = || { id += 1; id };
        c.go_to(5, now, &mut next).unwrap();
        let stale = ChairmanAuthorityAck {
            state: Some(first.clone()),
            applied: true,
            slide: Some(1),
            sequence: 0,
            error: None
        };
        assert!(!c.on_chairman_ack("a", 1, &stale, now).unwrap());
        assert_eq!(c.control_source(), ControlSource::Operator);
        force_all_ready(&mut c);
        let retry = now + CHAIRMAN_RETRY_DELAY + Duration::from_millis(1);
        let second = c.chairman_prepare_tick(retry).unwrap().unwrap();
        assert!(second.authority_epoch > first.authority_epoch);
        let ack = ChairmanAuthorityAck {
            state: Some(second),
            applied: true,
            slide: Some(5),
            sequence: 0,
            error: None
        };
        assert!(c.on_chairman_ack("a", 1, &ack, retry).unwrap());
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(5));
    }

    #[test]
    fn chairman_navigation_updates_group_without_reverse_goto() {
        let (mut c, now) = chairman_group();
        complete_assignment(&mut c, "a", now).unwrap();
        let epoch = c.chairman_state_for_agent("a").unwrap().authority_epoch;
        let mut id = 4000;
        let mut next = || { id += 1; id };
        let plan = c
            .on_chairman_navigation("a", 1, &chairman_event(epoch, 1, 3), now, &mut next)
            .unwrap();
        assert!(plan.commands.iter().all(|command| command.agent_id == "b"),
            "председатель не получает обратный GoTo");
        assert_eq!(plan.commands.len(), 1);
        assert_eq!(plan.commands[0].position, 3);
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(3));
        assert_eq!(c.sync_summary(), Some((1, 2)));
        let mut confirmed = status(10, 3, 0, 2);
        confirmed.session_id = 1;
        let repeat = c.on_status("a", &confirmed, now);
        assert!(repeat.commands.is_empty(), "подтверждение статуса не создаёт команду");
        assert!(c.chairman_state_for_agent("a").is_some());
    }

    #[test]
    fn chairman_click_updates_native_steps_and_raster_slide_only() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        let modes = BTreeMap::from([
            ("a".to_string(), DisplayMode::Native),
            ("b".to_string(), DisplayMode::Native),
            ("c".to_string(), DisplayMode::Raster),
        ]);
        c.start_with_modes(
            1,
            file(),
            vec![chairman_seed("a", 10), chairman_seed("b", 20), seed("c", 30)],
            &modes
        );
        c.update_slide_animation_capability("a", true);
        c.update_slide_animation_capability("b", true);
        for id in ["a", "b", "c"] {
            c.authorize_session(id, 1);
        }
        c.on_status("a", &status_click(10, 1, 0, 3, 0, 1), now);
        c.on_status("b", &status_click(20, 1, 0, 3, 0, 1), now);
        c.on_status("c", &raster_status(30, 1, 0, 1), now);
        complete_assignment(&mut c, "a", now).unwrap();
        assert!(
            c.request_display_mode("a", DisplayMode::Raster, now).is_err(),
            "действующего председателя нельзя переключить в Raster"
        );
        let epoch = c.chairman_state_for_agent("a").unwrap().authority_epoch;
        let mut id = 4200;
        let mut next = || { id += 1; id };

        let mut click = chairman_event(epoch, 1, 1);
        click.click_index = Some(1);
        click.click_count = Some(3);
        let plan = c.on_chairman_navigation("a", 1, &click, now, &mut next).unwrap();
        assert_eq!(c.active().unwrap().target_click, Some(1));
        assert_eq!(
            plan.commands.len(),
            1,
            "Raster не получает шаг анимации: {:?}",
            plan.commands
        );
        assert_eq!(plan.commands[0].agent_id, "b");
        assert_eq!(plan.commands[0].click_index, Some(1));
        assert!(!plan.commands.iter().any(|command| command.agent_id == "a"));

        let mut hyperlink = chairman_event(epoch, 2, 2);
        hyperlink.click_index = Some(0);
        hyperlink.click_count = Some(3);
        let plan = c.on_chairman_navigation("a", 1, &hyperlink, now, &mut next).unwrap();
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(2));
        assert_eq!(c.active().unwrap().target_click, Some(0));
        let b = plan
            .commands
            .iter()
            .find(|command| command.agent_id == "b")
            .expect("Native получает шаг");
        assert_eq!(b.click_index, Some(0));
        let c_command = plan
            .commands
            .iter()
            .find(|command| command.agent_id == "c")
            .expect("Raster получает новый слайд");
        assert_eq!(c_command.position, ShowPosition::Indexed(2));
        assert_eq!(c_command.click_index, None);
    }

    #[test]
    fn chairman_media_targets_selected_shape_without_loop() {
        use presentator_fleet::protocol::{ChairmanMediaCommand, MediaControl};
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(
            1,
            file(),
            vec![chairman_seed("a", 10), chairman_seed("b", 20)]
        );
        c.update_embedded_media_capability("a", true);
        c.update_embedded_media_capability("b", true);
        for id in ["a", "b"] {
            c.authorize_session(id, 1);
        }
        c.on_status(
            "a",
            &status_with_media(10, 1, vec![media_obj(5, true), media_obj(6, false)], 1),
            now
        );
        c.on_status(
            "b",
            &status_with_media(20, 1, vec![media_obj(5, true), media_obj(6, false)], 1),
            now
        );
        complete_assignment(&mut c, "a", now).unwrap();
        let quiet = c.on_status(
            "a",
            &status_with_media(10, 1, vec![media_obj(5, true), media_obj(6, false)], 2),
            now
        );
        assert!(
            quiet.media.is_empty(),
            "изменение Player.State не создаёт групповое медианамерение"
        );
        let epoch = c.chairman_state_for_agent("a").unwrap().authority_epoch;
        let mut id = 4300;
        let mut next = || { id += 1; id };
        assert!(
            c.media_control(1, 5, MediaControl::Play, &mut next).is_ok(),
            "operator_rights_preserved"
        );
        let command = ChairmanMediaCommand {
            show_id: 10,
            presentation_sha256: file().sha256,
            slide: 1,
            shape_id: 6,
            authority_epoch: epoch,
            sequence: 1,
            control: MediaControl::Restart
        };
        let plan = c
            .on_chairman_media_command("a", 1, &command, &mut next)
            .unwrap();
        assert_eq!(plan.media.len(), 2, "явная команда идёт и председателю, и Native-участнику");
        assert!(plan.media.iter().any(|command| command.agent_id == "a"));
        assert!(plan.media.iter().any(|command| command.agent_id == "b"));
        assert!(plan.media.iter().all(|command| command.shape_id == 6));
        assert!(plan
            .media
            .iter()
            .all(|command| command.control == MediaControl::Restart));
        assert_ne!(
            plan.media[0].operation_id,
            plan.media[1].operation_id,
            "каждое устройство получает отдельную операцию"
        );
        let repeat = c
            .on_chairman_media_command("a", 1, &command, &mut next)
            .unwrap();
        assert!(repeat.media.is_empty(), "повторная sequence не выполняется");
        let mut wrong_shape = command.clone();
        wrong_shape.sequence = 2;
        wrong_shape.shape_id = 99;
        assert!(c
            .on_chairman_media_command("a", 1, &wrong_shape, &mut next)
            .is_err());
        let mut wrong_slide = command.clone();
        wrong_slide.sequence = 2;
        wrong_slide.slide = 2;
        assert!(c
            .on_chairman_media_command("a", 1, &wrong_slide, &mut next)
            .is_err());
        let mut wrong_sha = command.clone();
        wrong_sha.sequence = 2;
        wrong_sha.presentation_sha256 = "b".repeat(64);
        assert!(c
            .on_chairman_media_command("a", 1, &wrong_sha, &mut next)
            .is_err());
        c.capture_control().unwrap();
        let mut after_revoke = command.clone();
        after_revoke.sequence = 3;
        assert!(c
            .on_chairman_media_command("a", 1, &after_revoke, &mut next)
            .is_err());
    }

    #[test]
    fn chairman_media_executes_on_single_native_and_skips_raster() {
        use presentator_fleet::protocol::{ChairmanMediaCommand, MediaControl};
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        let modes = BTreeMap::from([
            ("a".to_string(), DisplayMode::Native),
            ("c".to_string(), DisplayMode::Raster),
        ]);
        c.start_with_modes(
            1,
            file(),
            vec![chairman_seed("a", 10), seed("c", 30)],
            &modes
        );
        c.update_embedded_media_capability("a", true);
        for id in ["a", "c"] {
            c.authorize_session(id, 1);
        }
        c.on_status(
            "a",
            &status_with_media(10, 1, vec![media_obj(5, true)], 1),
            now
        );
        c.on_status("c", &raster_status(30, 1, 0, 1), now);
        complete_assignment(&mut c, "a", now).unwrap();
        let epoch = c.chairman_state_for_agent("a").unwrap().authority_epoch;
        let mut id = 4320;
        let mut next = || { id += 1; id };
        let command = ChairmanMediaCommand {
            show_id: 10,
            presentation_sha256: file().sha256,
            slide: 1,
            shape_id: 5,
            authority_epoch: epoch,
            sequence: 1,
            control: MediaControl::Play
        };
        let plan = c
            .on_chairman_media_command("a", 1, &command, &mut next)
            .unwrap();
        assert_eq!(plan.media.len(), 1, "Raster не получает MediaControl");
        assert_eq!(plan.media[0].agent_id, "a");
        assert_eq!(plan.media[0].control, MediaControl::Play);
    }

    #[test]
    fn chairman_ordinary_agent_and_stale_epoch_do_not_change_target() {
        let (mut c, now) = chairman_group();
        let mut id = 4100;
        let mut next = || { id += 1; id };
        complete_assignment(&mut c, "a", now).unwrap();
        let mut old_epoch = c.chairman_state_for_agent("a").unwrap().authority_epoch;
        let before = c.active().unwrap().target_slide;
        assert!(c
            .on_chairman_navigation("b", 1, &chairman_event(old_epoch, 1, 5), now, &mut next)
            .is_err());
        let mut wrong_sha = chairman_event(old_epoch, 1, 5);
        wrong_sha.presentation_sha256 = "b".repeat(64);
        assert!(c
            .on_chairman_navigation("a", 1, &wrong_sha, now, &mut next)
            .is_err());
        let mut wrong_show = chairman_event(old_epoch, 1, 5);
        wrong_show.show_id = 99;
        assert!(c
            .on_chairman_navigation("a", 1, &wrong_show, now, &mut next)
            .is_err());
        assert_eq!(c.active().unwrap().target_slide, before);
        c.capture_control().unwrap();
        old_epoch = 1;
        assert!(c
            .on_chairman_navigation("a", 1, &chairman_event(old_epoch, 2, 6), now, &mut next)
            .is_err());
        assert_eq!(c.active().unwrap().target_slide, before, "старый epoch игнорируется");
        assert_eq!(c.control_source(), ControlSource::Operator);
    }

    #[test]
    fn chairman_arbitrary_slide_jump_and_fast_changes_use_latest_target() {
        let (mut c, now) = chairman_group();
        complete_assignment(&mut c, "a", now).unwrap();
        let epoch = c.chairman_state_for_agent("a").unwrap().authority_epoch;
        let mut id = 4300;
        let mut next = || { id += 1; id };
        let first = c
            .on_chairman_navigation("a", 1, &chairman_event(epoch, 1, 10), now, &mut next)
            .unwrap();
        assert!(first.commands.iter().all(|command| command.agent_id == "b"));
        assert_eq!(first.commands[0].position, 10);
        let back = c
            .on_chairman_navigation("a", 1, &chairman_event(epoch, 2, 3), now, &mut next)
            .unwrap();
        assert!(back.commands.iter().all(|command| command.agent_id == "b"));
        assert_eq!(back.commands[0].position, 3);
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(3));
        assert!(c
            .on_chairman_navigation("a", 1, &chairman_event(epoch, 2, 10), now, &mut next)
            .is_ok_and(|plan| plan.commands.is_empty()), "устаревшая последовательность не применяется");
    }

    #[test]
    fn video_chairman_assignment_rejects_missing_runtime_and_reissues_for_new_material() {
        use presentator_fleet::protocol::VideoPhase;
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, video_file(), vec![video_chair_seed("a", 10)]);
        enable_video_chairman(&mut c, &["a"]);
        c.authorize_session("a", 1);
        assert!(
            c.begin_chairman_transfer("a", now)
                .unwrap_err()
                .contains("VideoRuntime")
        );
        c.on_status("a", &video_chair_status(10, VideoPhase::Ready, 1, Some(false), None), now);
        assert!(c.begin_chairman_transfer("a", now).unwrap());
        let first = c.chairman_prepare_tick(now).unwrap().expect("authority");
        c.on_chairman_authority_delivered("a", 1, &Some(first.clone()), &Ok(()), now);
        c.on_chairman_ack_reconciled(
            "a",
            1,
            &presentator_fleet::protocol::ChairmanAuthorityAck {
                state: Some(first.clone()),
                applied: true,
                slide: None,
                sequence: 0,
                error: None
            },
            now,
            &mut || 1
        )
        .unwrap();
        // Новый доклад с тем же проверенным видео: назначение сохраняется,
        // старое право отзывается и epoch выдаётся заново.
        c.start(2, video_file(), vec![video_chair_seed("a", 30)]);
        enable_video_chairman(&mut c, &["a"]);
        assert_eq!(c.chairman_appointment(), Some("a"));
        assert!(c.chairman_state_for_agent("a").is_none());
        c.on_status("a", &video_chair_status(30, VideoPhase::Ready, 1, Some(false), None), now);
        c.authorize_session("a", 1);
        // start_with_modes уже создала подготовку для сохранённого назначения;
        // повторный begin может вернуть false, но новое право всё равно выдаётся.
        let _ = c.begin_chairman_transfer("a", now).unwrap();
        let second = c.chairman_prepare_tick(now).unwrap().expect("new authority");
        assert!(
            second.authority_epoch > first.authority_epoch,
            "epoch не переносится на новый материал"
        );
        assert_eq!(second.show_id, 30);
    }

    #[test]
    fn video_chairman_appointment_survives_ppt_video_ppt_without_old_epoch() {
        let (mut c, now) = chairman_group();
        let first_epoch = complete_assignment(&mut c, "a", now).unwrap();
        let video = FileMeta {
            sha256: "9".repeat(64),
            size: 2048,
            name: "clip.mp4".into()
        };
        c.start(2, video, vec![video_chair_seed("a", 40)]);
        enable_video_chairman(&mut c, &["a"]);
        assert_eq!(c.chairman_appointment(), Some("a"));
        assert_eq!(c.control_source(), ControlSource::Operator);
        let transfer = c.chairman_transfer().expect("video authority prepared");
        assert_eq!(transfer.kind, MaterialKind::Video);
        assert_eq!(
            c.chairman_state_for_agent("a"),
            None,
            "старый epoch не переносится"
        );
        // Затем возврат к PowerPoint: назначение сохраняется и снова требует
        // отдельного подтверждения для нового материала.
        c.start(3, file(), vec![chairman_seed("a", 50)]);
        assert_eq!(c.chairman_appointment(), Some("a"));
        let transfer = c.chairman_transfer().expect("ppt authority prepared");
        assert_eq!(transfer.kind, MaterialKind::PowerPoint);
        assert!(first_epoch > 0);
    }


    #[test]
    fn shared_chairman_accepts_operator_native_and_ooxml_navigation() {
        use presentator_fleet::protocol::NativeAction;
        let (mut c, now) = chairman_group();
        c.update_native_action_capability("a", true);
        let epoch = complete_assignment(&mut c, "a", now).unwrap();
        let mut id = 8800;
        let mut next = || { id += 1; id };
        let plan = c.native_action(NativeAction::Next, now, &mut next).unwrap();
        assert!(plan.native_actions.iter().all(|action| action.agent_id == "a"));
        assert_eq!(c.chairman_state_for_agent("a").unwrap().authority_epoch, epoch);

        let active = c.active.as_mut().unwrap();
        active.local_engine_generation = EngineGeneration(7);
        active.local_engine_phase = crate::playback::PlaybackPhase::Active;
        let operation = c.begin_local_navigation(
            901,
            crate::playback::PlaybackNavAction::Next,
            7,
            now,
            &mut next,
        ).unwrap();
        assert!(operation > 0);
        assert_eq!(c.active.as_ref().unwrap().local_navigation.len(), 1);
        assert_eq!(c.control_source(), ControlSource::Chairman("a".into()));
    }

    #[test]
    fn cancel_active_chairman_revokes_navigation_without_closing_participant() {
        let (mut c, now) = chairman_group();
        let epoch = complete_assignment(&mut c, "a", now).unwrap();
        c.cancel_chairman_transfer().unwrap();
        assert_eq!(c.control_source(), ControlSource::Operator);
        assert!(c.active().unwrap().participants["a"].online);
        assert!(!c.active().unwrap().closing);
        let mut next = || 9900;
        assert!(c.on_chairman_navigation(
            "a",
            1,
            &chairman_event(epoch, 2, 2),
            now,
            &mut next,
        ).is_err());
    }


    fn prepare_ooxml_chairman(c: &mut ShowCoordinator, step: i32, count: i32) {
        let active = c.active.as_mut().unwrap();
        active.local_ooxml = true;
        active.local_engine_generation = EngineGeneration(7);
        active.local_engine_phase = crate::playback::PlaybackPhase::Active;
        active.target_click = Some(step);
        active.target_click_count = Some(count);
        active.operator_observed = Some(PlaybackPosition {
            slide: active.target_slide.index(),
            click: Some(step),
            click_count: Some(count),
        });
    }

    fn correction_outcome(
        c: &ShowCoordinator,
        effect_id: u64,
        action: crate::playback::PlaybackNavAction,
        before: i32,
        after: i32,
        outcome: NavigationOutcome,
    ) -> crate::playback::LocalNavigationOutcome {
        let active = c.active().unwrap();
        crate::playback::LocalNavigationOutcome {
            effect_id,
            engine_generation: 7,
            group_id: active.group_id,
            material_sha256: active.material.sha256.clone(),
            authority_epoch: c.authority_epoch,
            action,
            observation: crate::playback::NavigationObservation {
                outcome,
                before: crate::playback::NavigationPosition {
                    slide: active.target_slide.index(),
                    step: Some(before),
                    step_count: Some(3),
                    animation_running: Some(false),
                },
                after: crate::playback::NavigationPosition {
                    slide: active.target_slide.index(),
                    step: Some(after),
                    step_count: Some(3),
                    animation_running: Some(false),
                },
                execution_ms: Some(1),
            },
        }
    }

    #[test]
    fn chairman_sequence_outcomes_reject_duplicates_and_late_events() {
        let (mut c, now) = chairman_group();
        let epoch = complete_assignment(&mut c, "a", now).unwrap();
        let mut id = 10_000;
        let next = &mut || { id += 1; id };
        for sequence in [1, 2] {
            let plan = c
                .on_chairman_navigation("a", 1, &chairman_event(epoch, sequence, sequence as u32 + 1), now, next)
                .unwrap();
            assert_eq!(plan.chairman_navigation.unwrap().disposition, ChairmanNavigationDisposition::Accepted);
        }
        let target = c.active().unwrap().target_slide;
        let duplicate = c
            .on_chairman_navigation("a", 1, &chairman_event(epoch, 2, 9), now, next)
            .unwrap();
        assert_eq!(duplicate.chairman_navigation.unwrap().disposition, ChairmanNavigationDisposition::Duplicate);
        assert!(duplicate.commands.is_empty());
        let late = c
            .on_chairman_navigation("a", 1, &chairman_event(epoch, 1, 8), now, next)
            .unwrap();
        assert_eq!(late.chairman_navigation.unwrap().disposition, ChairmanNavigationDisposition::Stale);
        assert!(late.commands.is_empty());
        assert_eq!(c.active().unwrap().target_slide, target);
        let newest = c
            .on_chairman_navigation("a", 1, &chairman_event(epoch, 9, 9), now, next)
            .unwrap();
        assert_eq!(newest.chairman_navigation.unwrap().disposition, ChairmanNavigationDisposition::Accepted);
        let late = c
            .on_chairman_navigation("a", 1, &chairman_event(epoch, 8, 2), now, next)
            .unwrap();
        assert_eq!(late.chairman_navigation.unwrap().disposition, ChairmanNavigationDisposition::Stale);
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(9));
    }

    #[test]
    fn chairman_supported_animation_uses_fifo_without_feedback_or_user_intent() {
        let (mut c, now) = chairman_group();
        let epoch = complete_assignment(&mut c, "a", now).unwrap();
        prepare_ooxml_chairman(&mut c, 0, 3);
        let mut id = 11_000;
        let next = &mut || { id += 1; id };
        let mut click = chairman_event(epoch, 1, 1);
        click.click_index = Some(1);
        click.click_count = Some(3);
        let plan = c.on_chairman_navigation("a", 1, &click, now, next).unwrap();
        let accepted = plan.chairman_navigation.clone().unwrap();
        assert_eq!(accepted.disposition, ChairmanNavigationDisposition::Accepted);
        assert_eq!(accepted.ooxml_action, Some(crate::playback::PlaybackNavAction::Next));
        assert!(plan.commands.iter().all(|command| command.agent_id != "a"));
        let history = c.active().unwrap().navigation_history.len();
        c.begin_chairman_navigation(901, crate::playback::PlaybackNavAction::Next, 7, &accepted, now, next)
            .unwrap();
        assert_eq!(c.active().unwrap().local_navigation.len(), 1);
        let feedback = c.complete_local_navigation(
            correction_outcome(&c, 901, crate::playback::PlaybackNavAction::Next, 0, 1, NavigationOutcome::AnimationStarted),
            now,
            next,
        ).unwrap();
        assert!(feedback.commands.is_empty() && feedback.native_actions.is_empty());
        assert_eq!(c.active().unwrap().operator_observed.unwrap().click, Some(1));
        assert_eq!(c.active().unwrap().navigation_history.len(), history);
        assert!(c.active().unwrap().current_navigation.is_none());

        c.begin_local_navigation(902, crate::playback::PlaybackNavAction::Next, 7, now, next).unwrap();
        c.complete_local_navigation(
            correction_outcome(&c, 902, crate::playback::PlaybackNavAction::Next, 1, 2, NavigationOutcome::AnimationStarted),
            now,
            next,
        ).unwrap();
        assert_eq!(c.active().unwrap().navigation_history.len(), history + 1);
        assert_eq!(c.active().unwrap().target_click, Some(1));
        assert_eq!(c.active().unwrap().operator_observed.unwrap().click, Some(2));
        click.sequence = 2;
        click.click_index = Some(2);
        let plan = c.on_chairman_navigation("a", 1, &click, now, next).unwrap();
        let already_applied = plan.chairman_navigation.clone().unwrap();
        assert_eq!(already_applied.disposition, ChairmanNavigationDisposition::Accepted);
        assert_eq!(already_applied.ooxml_action, None);
        click.sequence = 3;
        click.click_index = Some(3);
        let plan = c.on_chairman_navigation("a", 1, &click, now, next).unwrap();
        let accepted = plan.chairman_navigation.clone().unwrap();
        assert_eq!(accepted.ooxml_action, Some(crate::playback::PlaybackNavAction::Next));
        c.begin_chairman_navigation(903, crate::playback::PlaybackNavAction::Next, 7, &accepted, now, next)
            .unwrap();
        c.complete_local_navigation(
            correction_outcome(&c, 903, crate::playback::PlaybackNavAction::Next, 2, 3, NavigationOutcome::AnimationStarted),
            now,
            next,
        ).unwrap();
        click.sequence = 4;
        click.click_index = Some(2);
        let plan = c.on_chairman_navigation("a", 1, &click, now, next).unwrap();
        let accepted = plan.chairman_navigation.clone().unwrap();
        assert_eq!(accepted.ooxml_action, Some(crate::playback::PlaybackNavAction::Previous));
        c.begin_chairman_navigation(904, crate::playback::PlaybackNavAction::Previous, 7, &accepted, now, next)
            .unwrap();
        let feedback = c.complete_local_navigation(
            correction_outcome(&c, 904, crate::playback::PlaybackNavAction::Previous, 3, 2, NavigationOutcome::PreviousStep),
            now,
            next,
        ).unwrap();
        assert!(feedback.commands.is_empty() && feedback.native_actions.is_empty());
        assert_eq!(c.active().unwrap().navigation_history.len(), history + 1);
        assert_eq!(c.chairman_state_for_agent("a").unwrap().authority_epoch, epoch);
    }

    #[test]
    fn chairman_coalesced_or_cross_slide_animation_requires_reconciliation() {
        let (mut c, now) = chairman_group();
        let epoch = complete_assignment(&mut c, "a", now).unwrap();
        prepare_ooxml_chairman(&mut c, 0, 3);
        let next = &mut || 12_000;
        let mut coalesced = chairman_event(epoch, 7, 1);
        coalesced.click_index = Some(2);
        coalesced.click_count = Some(3);
        let plan = c.on_chairman_navigation("a", 1, &coalesced, now, next).unwrap();
        let outcome = plan.chairman_navigation.unwrap();
        assert_eq!(outcome.disposition, ChairmanNavigationDisposition::RequiresReconciliation);
        assert_eq!(outcome.ooxml_action, None);
        assert!(c.active().unwrap().participants["a"].native_navigation.requires_reconciliation);
        assert!(c.active().unwrap().participants["a"].native_navigation.visual_phase_unknown);
        prepare_ooxml_chairman(&mut c, 0, 3);
        let mut cross_slide = chairman_event(epoch, 9, 2);
        cross_slide.click_index = Some(1);
        cross_slide.click_count = Some(2);
        let plan = c.on_chairman_navigation("a", 1, &cross_slide, now, next).unwrap();
        let outcome = plan.chairman_navigation.unwrap();
        assert_eq!(outcome.disposition, ChairmanNavigationDisposition::RequiresReconciliation);
        assert_eq!(outcome.ooxml_action, Some(crate::playback::PlaybackNavAction::GoTo(2)));
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(2));
        assert_eq!(c.active().unwrap().target_click, None);
        assert!(c.active().unwrap().participants["a"].native_navigation.visual_phase_unknown);
        assert_eq!(c.active().unwrap().local_navigation.len(), 0);
    }

    #[test]
    fn chairman_reconciliation_executes_one_absolute_action_without_outcome_replay() {
        let (mut c, now) = chairman_group();
        let epoch = complete_assignment(&mut c, "a", now).unwrap();
        prepare_ooxml_chairman(&mut c, 0, 3);
        let mut id = 12_100;
        let next = &mut || { id += 1; id };
        let mut cross_slide = chairman_event(epoch, 1, 2);
        cross_slide.click_index = Some(1);
        cross_slide.click_count = Some(2);
        let plan = c.on_chairman_navigation("a", 1, &cross_slide, now, next).unwrap();
        let outcome = plan.chairman_navigation.unwrap();
        assert_eq!(outcome.disposition, ChairmanNavigationDisposition::RequiresReconciliation);
        assert_eq!(outcome.ooxml_action, Some(crate::playback::PlaybackNavAction::GoTo(2)));

        let mut relative = outcome.clone();
        relative.ooxml_action = Some(crate::playback::PlaybackNavAction::Next);
        assert!(c.begin_chairman_navigation(
            12_101,
            crate::playback::PlaybackNavAction::Next,
            7,
            &relative,
            now,
            next,
        ).is_err());
        assert!(c.active().unwrap().local_navigation.is_empty());

        c.begin_chairman_navigation(
            12_102,
            crate::playback::PlaybackNavAction::GoTo(2),
            7,
            &outcome,
            now,
            next,
        ).unwrap();
        assert_eq!(c.active().unwrap().local_navigation.len(), 1);
        assert!(c.begin_chairman_navigation(
            12_103,
            crate::playback::PlaybackNavAction::GoTo(2),
            7,
            &outcome,
            now,
            next,
        ).is_err());
        assert_eq!(c.active().unwrap().local_navigation.len(), 1);

        let mut terminal = correction_outcome(
            &c,
            12_102,
            crate::playback::PlaybackNavAction::GoTo(2),
            0,
            1,
            NavigationOutcome::SlideChanged,
        );
        terminal.observation.before.slide = Some(1);
        terminal.observation.after.slide = Some(2);
        let completed = c.complete_local_navigation(terminal, now, next).unwrap();
        assert!(completed.commands.is_empty() && completed.native_actions.is_empty());
        assert!(c.active().unwrap().local_navigation.is_empty());
        assert!(c.begin_chairman_navigation(
            12_104,
            crate::playback::PlaybackNavAction::GoTo(2),
            7,
            &outcome,
            now,
            next,
        ).is_err());
        assert!(c.active().unwrap().local_navigation.is_empty());

        let duplicate = c.on_chairman_navigation("a", 1, &cross_slide, now, next).unwrap();
        assert_eq!(duplicate.chairman_navigation.unwrap().disposition, ChairmanNavigationDisposition::Duplicate);
        assert!(duplicate.commands.is_empty() && duplicate.native_actions.is_empty());
    }

    #[test]
    fn deferred_chairman_event_is_bounded_duplicate_safe_and_revalidated() {
        let (mut c, now) = chairman_group();
        let epoch = complete_assignment(&mut c, "a", now).unwrap();
        prepare_ooxml_chairman(&mut c, 0, 3);
        c.update_native_action_capability("a", true);
        let mut id = 13_000;
        let next = &mut || { id += 1; id };
        let native = c.native_action(presentator_fleet::protocol::NativeAction::Next, now, next).unwrap();
        let operation = native.native_actions[0].operation_id;
        let mut event = chairman_event(epoch, 5, 1);
        event.click_index = Some(1);
        event.click_count = Some(3);
        let deferred = c.on_chairman_navigation("a", 1, &event, now, next).unwrap();
        assert_eq!(deferred.chairman_navigation.unwrap().disposition, ChairmanNavigationDisposition::Deferred);
        assert_eq!(c.active().unwrap().target_click, Some(0));
        let duplicate = c.on_chairman_navigation("a", 1, &event, now, next).unwrap();
        assert_eq!(duplicate.chairman_navigation.unwrap().disposition, ChairmanNavigationDisposition::Duplicate);
        let stale = c.on_chairman_navigation("a", 1, &chairman_event(epoch, 4, 8), now, next).unwrap();
        assert_eq!(stale.chairman_navigation.unwrap().disposition, ChairmanNavigationDisposition::Stale);
        c.on_status("a", &status_click(10, 1, 0, 3, operation, 20), now);
        let accepted = c.drain_deferred_chairman_navigation(now, next).unwrap();
        assert_eq!(accepted.chairman_navigation.unwrap().disposition, ChairmanNavigationDisposition::Accepted);
        assert_eq!(c.active().unwrap().target_click, Some(1));
        assert!(c.active().unwrap().local_navigation.is_empty());
        assert!(c.chairman.as_ref().unwrap().deferred_navigation.is_none());
    }

    #[test]
    fn deferred_event_cannot_roll_back_completed_operator_intent() {
        let (mut c, now) = chairman_group();
        let epoch = complete_assignment(&mut c, "a", now).unwrap();
        prepare_ooxml_chairman(&mut c, 0, 3);
        let mut id = 14_000;
        let next = &mut || { id += 1; id };
        c.begin_local_navigation(990, crate::playback::PlaybackNavAction::Next, 7, now, next).unwrap();
        let event = chairman_event(epoch, 1, 2);
        let deferred = c.on_chairman_navigation("a", 1, &event, now, next).unwrap();
        assert_eq!(deferred.chairman_navigation.unwrap().disposition, ChairmanNavigationDisposition::Deferred);
        c.complete_local_navigation(
            crate::playback::LocalNavigationOutcome {
                effect_id: 990,
                engine_generation: 7,
                group_id: 1,
                material_sha256: file().sha256,
                authority_epoch: epoch,
                action: crate::playback::PlaybackNavAction::Next,
                observation: crate::playback::NavigationObservation {
                    outcome: NavigationOutcome::SlideChanged,
                    before: crate::playback::NavigationPosition { slide: Some(1), step: Some(0), step_count: Some(3), animation_running: Some(false) },
                    after: crate::playback::NavigationPosition { slide: Some(2), step: Some(0), step_count: Some(0), animation_running: Some(false) },
                    execution_ms: Some(1),
                },
            },
            now,
            next,
        ).unwrap();
        let before = c.active().unwrap().target_slide;
        let drained = c.drain_deferred_chairman_navigation(now, next).unwrap();
        assert_eq!(drained.chairman_navigation.unwrap().disposition, ChairmanNavigationDisposition::Stale);
        assert!(drained.commands.is_empty());
        assert_eq!(c.active().unwrap().target_slide, before);
    }


    #[test]
    fn chairman_animation_uses_ack_baseline_and_correlated_native_ack() {
        let (mut c, now) = chairman_group();
        c.on_status("a", &status_click(10, 1, 0, 3, 0, 2), now);
        let epoch = complete_assignment(&mut c, "a", now).unwrap();
        prepare_ooxml_chairman(&mut c, 0, 3);
        c.active.as_mut().unwrap().target_click = None;
        c.active.as_mut().unwrap().target_click_count = None;
        c.active.as_mut().unwrap().local_ooxml = false;
        c.observe_local_engine(crate::playback::LocalEngineObservation {
            group_id: 1,
            material_sha256: file().sha256,
            generation: EngineGeneration(7),
            kind: EngineKind::OoxmlPowerPoint,
            phase: crate::playback::PlaybackPhase::Active,
            position: Some(PlaybackPosition { slide: Some(1), click: Some(0), click_count: Some(3) }),
            video: None,
            authority_epoch: epoch,
        }, now);
        assert!(c.active().unwrap().local_ooxml);
        let mut id = 15_000;
        let next = &mut || { id += 1; id };
        let mut event = chairman_event(epoch, 1, 1);
        event.click_index = Some(1);
        event.click_count = Some(3);
        let plan = c.on_chairman_navigation("a", 1, &event, now, next).unwrap();
        assert_eq!(plan.chairman_navigation.unwrap().ooxml_action, Some(crate::playback::PlaybackNavAction::Next));
        assert_eq!(c.chairman.as_ref().unwrap().last_click_index, Some(1));

        c.update_native_action_capability("a", true);
        let native = c.native_action(presentator_fleet::protocol::NativeAction::Next, now, next).unwrap();
        let operation = native.native_actions[0].operation_id;
        c.on_status("a", &status_click(10, 1, 2, 3, operation, 3), now);
        assert_eq!(c.chairman.as_ref().unwrap().last_click_index, Some(2));
        c.active.as_mut().unwrap().operator_observed = Some(PlaybackPosition {
            slide: Some(1),
            click: Some(2),
            click_count: Some(3),
        });
        event.sequence = 2;
        event.click_index = Some(3);
        let plan = c.on_chairman_navigation("a", 1, &event, now, next).unwrap();
        assert_eq!(plan.chairman_navigation.unwrap().ooxml_action, Some(crate::playback::PlaybackNavAction::Next));
    }


    #[test]
    fn new_chairman_epoch_accepts_new_sequence_without_restoring_old_authority() {
        let (mut c, now) = chairman_group();
        let first_epoch = complete_assignment(&mut c, "a", now).unwrap();
        let mut id = 16_000;
        let next = &mut || { id += 1; id };
        c.on_chairman_navigation("a", 1, &chairman_event(first_epoch, 7, 7), now, next).unwrap();
        c.cancel_chairman_transfer().unwrap();
        let old = c.on_chairman_navigation("a", 1, &chairman_event(first_epoch, 8, 8), now, next);
        assert!(old.is_err());
        let second_epoch = complete_assignment(&mut c, "a", now).unwrap();
        assert!(second_epoch > first_epoch);
        let plan = c.on_chairman_navigation("a", 1, &chairman_event(second_epoch, 1, 2), now, next).unwrap();
        assert_eq!(plan.chairman_navigation.unwrap().disposition, ChairmanNavigationDisposition::Accepted);
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(2));
        let stale = c.on_chairman_navigation("a", 1, &chairman_event(first_epoch, 9, 9), now, next);
        assert!(stale.is_err());
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(2));
    }


    fn enable_explicit_chairman(c: &mut ShowCoordinator) {
        prepare_ooxml_chairman(c, 0, 3);
        c.update_native_action_capability("a", true);
        c.update_interactive_capabilities(
            "a",
            &presentator_fleet::protocol::AgentCapabilities {
                powerpoint: presentator_fleet::protocol::Capability::Detected,
                remote_show: true,
                slide_sync: true,
                native_action: true,
                chairman_control: true,
                chairman_ack: true,
                interactive_intent: true,
                chairman_explicit_input: true,
                interactive_next: true,
                interactive_previous: true,
                interactive_go_to_slide: true,
                ..presentator_fleet::protocol::AgentCapabilities::default()
            },
        );
        c.chairman.as_mut().unwrap().input_mode = presentator_fleet::protocol::ChairmanInputMode::Explicit;
    }

    fn explicit_intent(
        c: &ShowCoordinator,
        intent_id: u64,
        source_sequence: u64,
        action: presentator_fleet::protocol::InteractiveAction,
    ) -> presentator_fleet::protocol::InteractiveIntent {
        let chairman = c.chairman.as_ref().unwrap();
        presentator_fleet::protocol::InteractiveIntent {
            intent_id,
            source_sequence,
            session_id: chairman.session_id,
            show_id: chairman.show_id,
            presentation_sha256: chairman.material_sha256.clone(),
            authority_epoch: chairman.authority_epoch,
            action,
        }
    }

    #[test]
    fn explicit_chairman_two_next_actions_are_ordered_deduplicated_and_dispatched() {
        let (mut c, now) = chairman_group();
        c.on_status("a", &status_click(10, 1, 0, 3, 0, 2), now);
        complete_assignment(&mut c, "a", now).unwrap();
        enable_explicit_chairman(&mut c);
        let mut id = 20_000;
        let next = &mut || { id += 1; id };
        let first = explicit_intent(&c, 7001, 1, presentator_fleet::protocol::InteractiveAction::Next);
        let second = explicit_intent(&c, 7002, 2, presentator_fleet::protocol::InteractiveAction::Next);
        let accepted_first = c.begin_explicit_chairman_navigation("a", 1, &first, 7101, 7, now, next);
        let accepted_second = c.begin_explicit_chairman_navigation("a", 1, &second, 7102, 7, now, next);
        assert_eq!(accepted_first.ack.outcome, presentator_fleet::protocol::InteractiveIntentOutcome::Accepted);
        assert_eq!(accepted_second.ack.outcome, presentator_fleet::protocol::InteractiveIntentOutcome::Accepted);
        assert!(accepted_second.ack.controller_sequence > accepted_first.ack.controller_sequence);
        assert_ne!(accepted_first.ack.operation_id, accepted_second.ack.operation_id);
        assert_eq!(c.active().unwrap().local_navigation.len(), 2);
        let duplicate = c.begin_explicit_chairman_navigation("a", 1, &first, 7103, 7, now, next);
        assert_eq!(duplicate.ack.outcome, presentator_fleet::protocol::InteractiveIntentOutcome::Duplicate);
        assert_eq!(duplicate.ack.operation_id, accepted_first.ack.operation_id);
        assert_eq!(c.active().unwrap().local_navigation.len(), 2);
        let first_plan = c.complete_local_navigation(
            correction_outcome(&c, 7101, crate::playback::PlaybackNavAction::Next, 0, 1, NavigationOutcome::AnimationStarted),
            now,
            next,
        ).unwrap();
        assert!(first_plan.native_actions.iter().any(|action| action.agent_id == "a"));
        let second_plan = c.complete_local_navigation(
            correction_outcome(&c, 7102, crate::playback::PlaybackNavAction::Next, 1, 2, NavigationOutcome::AnimationStarted),
            now,
            next,
        ).unwrap();
        assert!(second_plan.native_actions.is_empty(), "второй Agent action ждёт первый in-flight");
        let first_native = first_plan.native_actions.iter().find(|action| action.agent_id == "a").unwrap();
        c.on_status("a", &status_click(10, 1, 1, 3, first_native.operation_id, 20), now);
        let pumped = c.pump_native_actions(Some("a"), now);
        assert!(pumped.native_actions.iter().any(|action| {
            action.agent_id == "a" && action.operation_id != first_native.operation_id
        }));
        assert!(c.active().unwrap().native_actions.iter().any(|tracking| {
            tracking.authority_agent == "a"
                && tracking.navigation_intent_id == accepted_second.ack.operation_id
        }));
        assert_eq!(c.active().unwrap().navigation_history.len(), 2);
        assert!(matches!(
            c.active().unwrap().last_navigation.as_ref().unwrap().source,
            presentator_engine_api::NavigationIntentSource::ChairmanExplicit { intent_id: 7002, source_sequence: 2, .. }
        ));
    }

    #[test]
    fn explicit_chairman_previous_goto_stale_unauthorized_and_partial_capabilities() {
        let (mut c, now) = chairman_group();
        complete_assignment(&mut c, "a", now).unwrap();
        enable_explicit_chairman(&mut c);
        let mut id = 21_000;
        let next = &mut || { id += 1; id };
        let previous = explicit_intent(&c, 7201, 1, presentator_fleet::protocol::InteractiveAction::Previous);
        assert_eq!(
            c.begin_explicit_chairman_navigation("a", 1, &previous, 7301, 7, now, next).ack.outcome,
            presentator_fleet::protocol::InteractiveIntentOutcome::Accepted
        );
        let go_to = explicit_intent(
            &c,
            7202,
            2,
            presentator_fleet::protocol::InteractiveAction::GoToSlide { slide_number: 3 },
        );
        let accepted = c.begin_explicit_chairman_navigation("a", 1, &go_to, 7302, 7, now, next);
        assert_eq!(accepted.action, Some(crate::playback::PlaybackNavAction::GoTo(3)));
        let stale = explicit_intent(&c, 7203, 1, presentator_fleet::protocol::InteractiveAction::Next);
        assert_eq!(
            c.begin_explicit_chairman_navigation("a", 1, &stale, 7303, 7, now, next).ack.outcome,
            presentator_fleet::protocol::InteractiveIntentOutcome::Stale
        );
        let wrong_agent = explicit_intent(&c, 7204, 3, presentator_fleet::protocol::InteractiveAction::Next);
        assert_eq!(
            c.begin_explicit_chairman_navigation("b", 1, &wrong_agent, 7304, 7, now, next).ack.outcome,
            presentator_fleet::protocol::InteractiveIntentOutcome::Stale
        );
        let mut wrong_epoch = explicit_intent(&c, 7205, 4, presentator_fleet::protocol::InteractiveAction::Next);
        wrong_epoch.authority_epoch += 1;
        assert_eq!(
            c.begin_explicit_chairman_navigation("a", 1, &wrong_epoch, 7305, 7, now, next).ack.outcome,
            presentator_fleet::protocol::InteractiveIntentOutcome::Stale
        );
        c.active.as_mut().unwrap().participants.get_mut("a").unwrap().interactive_previous = false;
        let unsupported = explicit_intent(&c, 7206, 5, presentator_fleet::protocol::InteractiveAction::Previous);
        assert_eq!(
            c.begin_explicit_chairman_navigation("a", 1, &unsupported, 7306, 7, now, next).ack.outcome,
            presentator_fleet::protocol::InteractiveIntentOutcome::Unsupported
        );
        let invalid_slide = explicit_intent(
            &c,
            7207,
            6,
            presentator_fleet::protocol::InteractiveAction::GoToSlide { slide_number: 0 },
        );
        assert_eq!(
            c.begin_explicit_chairman_navigation("a", 1, &invalid_slide, 7307, 7, now, next).ack.outcome,
            presentator_fleet::protocol::InteractiveIntentOutcome::Unsupported
        );
    }

    #[test]
    fn explicit_chairman_queue_overflow_has_busy_result_without_second_action() {
        let (mut c, now) = chairman_group();
        complete_assignment(&mut c, "a", now).unwrap();
        enable_explicit_chairman(&mut c);
        let mut id = 22_000;
        let next = &mut || { id += 1; id };
        for index in 0..MAX_LOCAL_NAVIGATION_INTENTS {
            c.begin_local_navigation(
                8000 + index as u64,
                crate::playback::PlaybackNavAction::Next,
                7,
                now,
                next,
            ).unwrap();
        }
        let intent = explicit_intent(&c, 8100, 1, presentator_fleet::protocol::InteractiveAction::Next);
        let busy = c.begin_explicit_chairman_navigation("a", 1, &intent, 8101, 7, now, next);
        assert_eq!(busy.ack.outcome, presentator_fleet::protocol::InteractiveIntentOutcome::Busy);
        assert!(busy.action.is_none());
        assert_eq!(c.active().unwrap().local_navigation.len(), MAX_LOCAL_NAVIGATION_INTENTS);
        let duplicate = c.begin_explicit_chairman_navigation("a", 1, &intent, 8102, 7, now, next);
        assert_eq!(duplicate.ack.outcome, presentator_fleet::protocol::InteractiveIntentOutcome::Busy);
        assert_eq!(c.active().unwrap().local_navigation.len(), MAX_LOCAL_NAVIGATION_INTENTS);
    }
