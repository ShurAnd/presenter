use super::*;

    #[test]
    fn steps_follow_three_click_animations_and_slide_boundaries() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, file(), vec![seed("a", 10), seed("b", 20)]);
        enable_animation(&mut c, &["a", "b"]);
        c.on_status("a", &status_click(10, 2, 0, 3, 0, 1), now);
        c.on_status("b", &status_click(20, 2, 0, 3, 0, 1), now);
        let mut id = 6700;
        let mut next = || {
            id += 1;
            id
        };
        let step = c.next(now, &mut next).unwrap();
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(2));
        assert_eq!(c.active().unwrap().target_click, Some(1));
        assert_eq!(step.commands.len(), 2);
        assert!(step.commands.iter().all(|command| command.click_index == Some(1)));
        apply_commands(&mut c, &step, 1, 3, 2, now);

        let step = c.next(now, &mut next).unwrap();
        assert_eq!(c.active().unwrap().target_click, Some(2));
        apply_commands(&mut c, &step, 2, 3, 3, now);
        let step = c.next(now, &mut next).unwrap();
        assert_eq!(c.active().unwrap().target_click, Some(3));
        apply_commands(&mut c, &step, 3, 3, 4, now);

        // После последнего шага следующий переход — на следующий слайд с
        // достоверным начальным ClickIndex=0.
        let step = c.next(now, &mut next).unwrap();
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(3));
        assert_eq!(c.active().unwrap().target_click, Some(0));
        assert!(step.commands.iter().all(|command| command.click_index == Some(0)));
        for command in &step.commands {
            let show_id = if command.agent_id == "a" { 10 } else { 20 };
            c.on_status(
                &command.agent_id,
                &status_click(show_id, 3, 0, 0, command.operation_id, 5),
                now
            );
        }

        // Previous с начала слайда возвращает предыдущий слайд в состояние
        // после всех анимаций (служебное -2, не шаг для UI).
        let step = c.prev(now, &mut next).unwrap();
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(2));
        assert_eq!(c.active().unwrap().target_click, Some(-2));
        assert!(step.commands.iter().all(|command| command.click_index == Some(-2)));
        for command in &step.commands {
            let show_id = if command.agent_id == "a" { 10 } else { 20 };
            c.on_status(
                &command.agent_id,
                &status_click(show_id, 2, 3, 3, command.operation_id, 6),
                now
            );
        }
        let step = c.prev(now, &mut next).unwrap();
        assert_eq!(c.active().unwrap().target_click, Some(2));
        assert!(step.commands.iter().all(|command| command.click_index == Some(2)));
    }

    #[test]
    fn direct_goto_resets_animation_and_mixed_second_pse_gets_slide_only() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        let mut modes = BTreeMap::new();
        modes.insert("b".to_string(), DisplayMode::Pse);
        c.start_with_modes(
            1,
            file(),
            vec![seed("a", 10), seed("b", 20)],
            &modes
        );
        enable_animation(&mut c, &["a"]);
        c.on_status("a", &status_click(10, 2, 0, 3, 0, 1), now);
        c.on_status("b", &second_pse_status(20, 2, 0, 1), now);
        let mut id = 6800;
        let mut next = || {
            id += 1;
            id
        };
        let step = c.next(now, &mut next).unwrap();
        assert_eq!(step.commands.len(), 1, "PSE не двигается внутри слайда");
        assert!(step
            .commands
            .iter()
            .any(|command| command.agent_id == "a" && command.click_index == Some(1)));
        assert!(!step.commands.iter().any(|command| command.agent_id == "b"));

        let direct = c.go_to(4, now, &mut next).unwrap();
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(4));
        assert_eq!(c.active().unwrap().target_click, None);
        assert!(direct.commands.iter().all(|command| command.click_index.is_none()));
        c.on_status("a", &status_click(10, 4, 0, 0, 0, 10), now);
        c.on_status("b", &second_pse_status(20, 4, 0, 10), now);
        let active = c.active().unwrap();
        // PSE не считается рассинхронизированным из-за отсутствия шагов.
        assert_ne!(active.participants["b"].state_in_group(active), SlideSyncState::OutOfSync);
    }

    #[test]
    fn group_native_buttons_follow_animation_steps_on_boundaries() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, file(), vec![seed("a", 10)]);
        enable_animation(&mut c, &["a"]);
        let status = |slide, click, count, seq| {
            let mut status = status_click(10, slide, click, count, 0, seq);
            status.total_slides = Some(3);
            status
        };
        c.on_status("a", &status(1, 0, 3, 1), now);
        assert_eq!(
            c.navigation_availability(),
            NavigationAvailability { prev: false, next: true },
            "первый слайд до анимаций: вперёд есть шаг"
        );
        c.on_status("a", &status(1, 2, 3, 2), now);
        assert_eq!(
            c.navigation_availability(),
            NavigationAvailability { prev: true, next: true },
            "после нескольких шагов назад уже можно"
        );
        c.on_status("a", &status(3, 1, 3, 3), now);
        assert_eq!(
            c.navigation_availability(),
            NavigationAvailability { prev: true, next: true },
            "последний слайд с оставшимися анимациями"
        );
        c.on_status("a", &status(3, 3, 3, 4), now);
        assert_eq!(
            c.navigation_availability(),
            NavigationAvailability { prev: true, next: false },
            "после последней анимации последнего слайда вперёд нельзя"
        );
    }

    #[test]
    fn group_single_slide_and_unknown_step_are_not_zero() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, file(), vec![seed("a", 10)]);
        enable_animation(&mut c, &["a"]);
        let status = |click: Option<i32>, count: Option<i32>, seq| {
            let mut status = status_click(10, 1, click.unwrap_or(0), count.unwrap_or(0), 0, seq);
            status.click_index = click;
            status.click_count = count;
            status.total_slides = Some(1);
            status
        };
        // Единственный слайд без достоверного шага: не считаем его нулевым.
        c.on_status("a", &status(None, None, 1), now);
        assert_eq!(
            c.navigation_availability(),
            NavigationAvailability { prev: true, next: true },
            "неизвестный шаг не блокирует потенциальный переход"
        );
        // Единственный слайд с анимациями: фактический шаг управляет кнопками.
        c.on_status("a", &status(Some(0), Some(2), 2), now);
        assert_eq!(
            c.navigation_availability(),
            NavigationAvailability { prev: false, next: true }
        );
        c.on_status("a", &status(Some(2), Some(2), 3), now);
        assert_eq!(
            c.navigation_availability(),
            NavigationAvailability { prev: true, next: false }
        );
        // Единственный слайд без анимаций: обе кнопки недоступны.
        c.on_status("a", &status(Some(0), Some(0), 4), now);
        assert_eq!(
            c.navigation_availability(),
            NavigationAvailability { prev: false, next: false }
        );
    }

    #[test]
    fn group_pending_target_prevents_skipping_animations() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, file(), vec![seed("a", 10)]);
        enable_animation(&mut c, &["a"]);
        let mut status = status_click(10, 1, 0, 1, 0, 1);
        status.total_slides = Some(1);
        c.on_status("a", &status, now);
        assert_eq!(
            c.navigation_availability(),
            NavigationAvailability { prev: false, next: true }
        );
        let mut id = 6900;
        let mut next = || {
            id += 1;
            id
        };
        c.next(now, &mut next).unwrap();
        assert_eq!(c.active().unwrap().target_click, Some(1));
        assert_eq!(
            c.navigation_availability(),
            NavigationAvailability { prev: true, next: false },
            "незавершённая команда учитывается по целевому шагу"
        );
        // Запоздавшее подтверждение старого шага не возвращает Next.
        let mut stale = status_click(10, 1, 0, 1, 0, 2);
        stale.total_slides = Some(1);
        c.on_status("a", &stale, now);
        assert_eq!(
            c.navigation_availability(),
            NavigationAvailability { prev: true, next: false },
            "целевой шаг важнее временного отставания подтверждений"
        );
    }

    #[test]
    fn missing_animation_data_waits_instead_of_skipping_slide() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, file(), vec![seed("a", 10)]);
        enable_animation(&mut c, &["a"]);
        c.on_status("a", &status(10, 1, 0, 1), now);
        let mut id = 6900;
        let mut next = || {
            id += 1;
            id
        };
        let error = c.next(now, &mut next).unwrap_err();
        assert!(
            error.contains("не подтверждён"),
            "отсутствие COM-данных не должно превращаться в переход по слайду: {error}"
        );
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(1));
        assert_eq!(c.active().unwrap().target_click, None);
    }

    #[test]
    fn native_action_is_not_a_click_target_and_updates_authority() {
        use presentator_fleet::protocol::NativeAction;
        let mut c = coordinator(true);
        let now = Instant::now();
        c.update_native_action_capability("a", true);
        c.update_native_action_capability("b", true);
        let mut shown_a = status(10, 1, 0, 1);
        shown_a.click_index = Some(1);
        shown_a.click_count = Some(3);
        let mut shown_b = status(20, 1, 0, 1);
        shown_b.click_index = Some(1);
        shown_b.click_count = Some(3);
        c.on_status("a", &shown_a, now);
        c.on_status("b", &shown_b, now);
        let mut id = 9600;
        let mut next = || { id += 1; id };
        let plan = c.native_action(NativeAction::Next, now, &mut next).unwrap();
        assert_eq!(plan.native_actions.len(), 2);
        assert!(plan.commands.is_empty(), "Native-действие не строит GotoClick");
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(1));
        assert_eq!(c.active().unwrap().target_click, None);
        let op_a = plan
            .native_actions
            .iter()
            .find(|command| command.agent_id == "a")
            .unwrap()
            .operation_id;
        let op_b = plan
            .native_actions
            .iter()
            .find(|command| command.agent_id == "b")
            .unwrap()
            .operation_id;
        assert_ne!(op_a, op_b);

        // Второе действие принято в per-Agent FIFO, но не отправляется до ACK первого.
        let second = c.native_action(NativeAction::Next, now, &mut next).unwrap();
        assert!(second.native_actions.is_empty());
        assert_eq!(c.active().unwrap().native_actions.len(), 4);
        let second_ops: Vec<u64> = c.active().unwrap().native_actions.iter()
            .filter(|tracking| tracking.send_state == NativeActionSendState::Queued)
            .map(|tracking| tracking.operation_id).collect();
        assert_eq!(second_ops.len(), 2);
        assert!(second_ops.iter().all(|operation| *operation != op_a && *operation != op_b));

        c.on_status("a", &status_click(10, 1, 2, 3, op_a, 2), now);
        c.on_status("b", &status_click(20, 1, 2, 3, op_b, 2), now);
        let sent_a = c.pump_native_actions(Some("a"), now);
        let sent_b = c.pump_native_actions(Some("b"), now);
        assert_eq!(sent_a.native_actions.len(), 1);
        assert_eq!(sent_b.native_actions.len(), 1);

        // Только ACK конкретного второго action Agent A обновляет его позицию;
        // это не является подтверждением Agent B.
        let second_a = sent_a.native_actions[0].operation_id;
        let mut actual = status(10, 2, second_a, 3);
        actual.click_index = Some(0);
        actual.click_count = Some(2);
        c.on_status("a", &actual, now);
        assert_eq!(
            c.active().unwrap().target_slide,
            ShowPosition::Indexed(2),
            "цель обновлена по подтверждённой телеметрии"
        );
        assert_eq!(c.active().unwrap().target_click, Some(0));
    }

    #[test]
    fn local_operator_click_is_sequential_and_never_returns_to_source() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.update_slide_animation_capability("a", true);
        c.update_absolute_click_capability("a", true);
        let mut shown = status(10, 2, 0, 1);
        shown.click_index = Some(1);
        shown.click_count = Some(3);
        c.on_status("a", &shown, now);
        c.active.as_mut().unwrap().restore_click = Some(1);
        let mut id = 100;
        let mut next = || { id += 1; id };
        let plan = c
            .local_operator_click(3, 2, Some(3), now, &mut next)
            .expect("локальное действие допустимо");
        assert_eq!(plan.commands.len(), 1);
        assert_eq!(plan.commands[0].position, ShowPosition::Indexed(3));
        assert_eq!(plan.commands[0].click_index, Some(2));
        assert!(
            !plan.commands[0].absolute_click,
            "обычный локальный шаг должен идти последовательным Native-путём, а не абсолютным GotoClick"
        );
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(3));
        assert_eq!(c.active().unwrap().target_click, Some(2));
        assert_eq!(
            c.active().unwrap().restore_click,
            None,
            "локальное действие отменяет сохранённый restore_click"
        );
        assert!(c
            .local_operator_click(3, 4, Some(3), now, &mut next)
            .is_err(), "шаг вне подтверждённого диапазона отклоняется");
    }

    #[test]
    fn manual_sync_corrects_step_unknown_position_and_mixed_modes() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_modes(
            1,
            file(),
            vec![seed("native", 10), seed("second_pse", 20), seed("old", 30)],
            &BTreeMap::from([("second_pse".to_string(), DisplayMode::Pse)])
        );
        c.update_slide_animation_capability("native", true);
        c.update_absolute_click_capability("native", true);
        c.active.as_mut().unwrap().target_slide = ShowPosition::Indexed(2);
        c.active.as_mut().unwrap().target_click = Some(3);
        c.active.as_mut().unwrap().target_click_count = Some(3);
        c.on_status("native", &status_click(10, 2, 1, 3, 0, 1), now);
        c.on_status("second_pse", &second_pse_status(20, 1, 0, 1), now);
        c.on_status("old", &status_click(30, 1, 0, 3, 0, 1), now);
        let mut id = 500;
        let mut next = || { id += 1; id };
        let sync = c.synchronize(now, &mut next).unwrap();
        assert_eq!(sync.commands.len(), 3);
        let native = sync.commands.iter().find(|command| command.agent_id == "native").unwrap();
        assert_eq!(native.position, ShowPosition::Indexed(2));
        assert_eq!(native.click_index, Some(3), "Native корректирует шаг");
        assert!(native.absolute_click, "коррекция шага абсолютная");
        let second_pse = sync.commands.iter().find(|command| command.agent_id == "second_pse").unwrap();
        assert_eq!(second_pse.position, ShowPosition::Indexed(2));
        assert_eq!(second_pse.click_index, None, "PSE получает только слайд");
        assert!(!second_pse.absolute_click);
        let old = sync.commands.iter().find(|command| command.agent_id == "old").unwrap();
        assert_eq!(old.position, ShowPosition::Indexed(2));
        assert_eq!(old.click_index, None, "старый Agent без шагов сравнивается по слайду");
        assert!(!old.absolute_click);
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(2));
        assert_eq!(c.active().unwrap().target_click, Some(3), "целевой шаг не сброшен");
    }

    #[test]
    fn manual_sync_uses_absolute_click_for_unknown_native_step() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, file(), vec![seed("a", 10)]);
        c.update_slide_animation_capability("a", true);
        c.active.as_mut().unwrap().target_slide = ShowPosition::Indexed(2);
        c.active.as_mut().unwrap().target_click = Some(2);
        c.active.as_mut().unwrap().target_click_count = Some(4);
        let mut shown = status(10, 2, 0, 1);
        shown.click_index = None;
        shown.click_count = None;
        c.on_status("a", &shown, now);
        let mut id = 600;
        let mut next = || { id += 1; id };
        let sync = c.synchronize(now, &mut next).unwrap();
        assert_eq!(sync.commands.len(), 1);
        assert_eq!(sync.commands[0].click_index, Some(2));
        assert!(sync.media.is_empty() && sync.open.is_empty());
    }

    #[test]
    fn partial_animation_capability_does_not_block_native_steps() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, file(), vec![seed("a", 10), seed("b", 20)]);
        c.update_slide_animation_capability("a", true);
        c.on_status("a", &status_click(10, 1, 0, 2, 0, 1), now);
        c.on_status("b", &status_click(20, 1, 0, 2, 0, 1), now);
        let mut id = 4500;
        let mut next = || { id += 1; id };
        let plan = c.next(now, &mut next).unwrap();
        assert_eq!(c.active().unwrap().target_click, Some(1));
        assert!(plan
            .commands
            .iter()
            .all(|command| command.agent_id == "a" && command.click_index == Some(1)));
        assert!(plan
            .notice
            .as_deref()
            .is_some_and(|notice| notice.contains("b")));
    }

    #[test]
    fn repeated_click_does_not_create_competing_operation() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.active.as_mut().unwrap().target_slide = ShowPosition::Indexed(2);
        let mut id = 8100;
        let mut next = || { id += 1; id };
        let first = c.restore_all(now, &mut next).unwrap();
        let operation = first.commands[0].operation_id;
        let second = c.restore_all(now + Duration::from_millis(10), &mut next).unwrap();
        assert!(second.commands.is_empty());
        assert!(second.open.is_empty());
        assert_eq!(c.active().unwrap().participants["a"].pending.as_ref().unwrap().operation_id, operation);
    }

    #[test]
    fn remote_next_uses_agent_click_count_without_local_runtime() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, file(), vec![seed("a", 10), seed("b", 20)]);
        enable_animation(&mut c, &["a", "b"]);
        c.on_status("a", &status_click(10, 1, 0, 4, 0, 1), now);
        c.on_status("b", &status_click(20, 1, 0, 4, 0, 1), now);
        let mut id = 84_000;
        let mut next = || {
            id += 1;
            id
        };
        let first = c.next(now, &mut next).unwrap();
        assert_eq!(first.commands.len(), 2);
        assert!(first.commands.iter().all(|command| command.click_index == Some(1)));
        assert_eq!(c.active().unwrap().target_click, Some(1));

        // Второй быстрый Next использует целевой шаг, а не отставшее
        // подтверждение, и не перескакивает на следующий слайд.
        let second = c.next(now, &mut next).unwrap();
        assert_eq!(second.commands.len(), 2);
        assert!(second.commands.iter().all(|command| command.click_index == Some(2)));
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(1));
        assert_eq!(c.active().unwrap().target_click, Some(2));
    }

    #[test]
    fn xml_expectations_advance_one_step_without_confirmed_click_count() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, file(), vec![seed("a", 10)]);
        enable_animation(&mut c, &["a"]);
        let mut status = status_click(10, 1, 0, 4, 0, 1);
        status.click_count = None;
        c.on_status("a", &status, now);
        c.set_animation_expectations(BTreeMap::from([(1, 4)]));
        let mut id = 88_000;
        let mut next = || {
            id += 1;
            id
        };
        let plan = c.next(now, &mut next).expect("XML-оценка подтверждает шаг");
        assert_eq!(plan.commands.len(), 1);
        assert_eq!(plan.commands[0].position, ShowPosition::Indexed(1));
        assert_eq!(plan.commands[0].click_index, Some(1));
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(1));
    }

    #[test]
    fn unknown_click_count_does_not_jump_to_next_slide() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, file(), vec![seed("a", 10)]);
        enable_animation(&mut c, &["a"]);
        let mut status = status_click(10, 1, 0, 4, 0, 1);
        status.click_count = None;
        c.on_status("a", &status, now);
        let mut id = 85_000;
        let mut next = || {
            id += 1;
            id
        };
        assert!(c.next(now, &mut next).is_err());
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(1));
        assert_eq!(c.active().unwrap().target_click, None);
    }

    #[test]
    fn mixed_group_sends_animation_steps_only_to_native() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        let modes = BTreeMap::from([
            ("a".to_string(), DisplayMode::Native),
            ("b".to_string(), DisplayMode::Pse),
        ]);
        c.start_with_modes(
            1,
            file(),
            vec![seed("a", 10), seed("b", 20)],
            &modes,
        );
        enable_animation(&mut c, &["a"]);
        c.on_status("a", &status_click(10, 1, 0, 2, 0, 1), now);
        c.on_status("b", &second_pse_status(20, 1, 0, 1), now);
        let mut id = 86_000;
        let mut next = || {
            id += 1;
            id
        };
        let plan = c.next(now, &mut next).unwrap();
        assert_eq!(plan.commands.len(), 1, "PSE не получает шаг анимации");
        assert_eq!(plan.commands[0].agent_id, "a");
        assert_eq!(plan.commands[0].click_index, Some(1));
    }

    #[test]
    fn conflicting_native_click_counts_do_not_advance_group() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, file(), vec![seed("a", 10), seed("b", 20)]);
        enable_animation(&mut c, &["a", "b"]);
        c.on_status("a", &status_click(10, 1, 0, 4, 0, 1), now);
        c.on_status("b", &status_click(20, 1, 0, 2, 0, 1), now);
        let mut id = 87_000;
        let mut next = || {
            id += 1;
            id
        };
        assert!(c.next(now, &mut next).is_err());
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(1));
        assert_eq!(c.active().unwrap().target_click, None);
    }


    fn ooxml_group(mixed: bool) -> (ShowCoordinator, Instant) {
        let mut c = ShowCoordinator::default();
        let seeds = if mixed {
            vec![seed("native", 10), seed("second_pse", 20)]
        } else {
            vec![seed("native", 10)]
        };
        c.start_with_modes(
            1,
            file(),
            seeds,
            &BTreeMap::from([("second_pse".to_string(), DisplayMode::Pse)]),
        );
        c.update_native_action_capability("native", true);
        c.authorize_session("native", 1);
        c.authorize_session("second_pse", 1);
        let now = Instant::now();
        c.on_status("native", &status_click(10, 1, 0, 1, 0, 1), now);
        if mixed {
            c.on_status("second_pse", &second_pse_status(20, 1, 0, 1), now);
        }
        let active = c.active.as_mut().unwrap();
        active.total_slides = Some(2);
        active.local_engine_generation = EngineGeneration(7);
        active.local_engine_phase = crate::playback::PlaybackPhase::Active;
        active.operator_observed = Some(PlaybackPosition {
            slide: Some(1),
            click: Some(0),
            click_count: Some(1),
        });
        active.operator_observed_at = Some(now);
        (c, now)
    }

    fn semantic_position(
        slide: u32,
        step: i32,
        running: bool,
    ) -> crate::playback::NavigationPosition {
        crate::playback::NavigationPosition {
            slide: Some(slide),
            step: Some(step),
            step_count: Some(1),
            animation_running: Some(running),
        }
    }

    fn semantic_outcome(
        effect_id: u64,
        action: crate::playback::PlaybackNavAction,
        outcome: NavigationOutcome,
        before: crate::playback::NavigationPosition,
        after: crate::playback::NavigationPosition,
    ) -> LocalNavigationOutcome {
        LocalNavigationOutcome {
            effect_id,
            engine_generation: 7,
            group_id: 1,
            material_sha256: file().sha256,
            authority_epoch: 0,
            action,
            observation: crate::playback::NavigationObservation {
                outcome,
                before,
                after,
                execution_ms: None,
            },
        }
    }

    #[test]
    fn ooxml_active_animation_completion_uses_guarded_native_next_without_second_pse_step() {
        let (mut c, now) = ooxml_group(true);
        let mut id = 1000;
        let mut next = || { id += 1; id };
        c.begin_local_navigation(101, crate::playback::PlaybackNavAction::Next, 7, now, &mut next)
            .unwrap();
        let started = c.complete_local_navigation(
            semantic_outcome(
                101,
                crate::playback::PlaybackNavAction::Next,
                NavigationOutcome::AnimationStarted,
                semantic_position(1, 0, false),
                semantic_position(1, 1, true),
            ),
            now,
            &mut next,
        ).unwrap();
        assert_eq!(started.native_actions.len(), 1);
        assert!(started.commands.is_empty(), "PSE не получает animation start");
        c.on_status(
            "native",
            &status_click(10, 1, 1, 1, started.native_actions[0].operation_id, 2),
            now,
        );

        c.begin_local_navigation(102, crate::playback::PlaybackNavAction::Next, 7, now, &mut next)
            .unwrap();
        let completed = c.complete_local_navigation(
            semantic_outcome(
                102,
                crate::playback::PlaybackNavAction::Next,
                NavigationOutcome::AnimationCompleted,
                semantic_position(1, 1, true),
                semantic_position(1, 1, false),
            ),
            now,
            &mut next,
        ).unwrap();
        assert_eq!(completed.native_actions.len(), 1);
        assert_eq!(completed.native_actions[0].action, presentator_fleet::protocol::NativeAction::Next);
        assert!(completed.commands.is_empty(), "completion не переключает PSE");
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(1));
        c.on_status(
            "native",
            &status_click(10, 1, 1, 1, completed.native_actions[0].operation_id, 3),
            now,
        );

        c.begin_local_navigation(103, crate::playback::PlaybackNavAction::Next, 7, now, &mut next)
            .unwrap();
        let changed = c.complete_local_navigation(
            semantic_outcome(
                103,
                crate::playback::PlaybackNavAction::Next,
                NavigationOutcome::SlideChanged,
                semantic_position(1, 1, false),
                semantic_position(2, 0, false),
            ),
            now,
            &mut next,
        ).unwrap();
        assert_eq!(changed.commands.len(), 2);
        assert!(changed.commands.iter().any(|command| command.agent_id == "native"));
        assert!(changed.commands.iter().any(|command| {
            command.agent_id == "second_pse" && command.click_index.is_none()
        }));
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(2));
        let duplicate = c.complete_local_navigation(
            semantic_outcome(
                103,
                crate::playback::PlaybackNavAction::Next,
                NavigationOutcome::SlideChanged,
                semantic_position(1, 1, false),
                semantic_position(2, 0, false),
            ),
            now,
            &mut next,
        ).unwrap();
        assert!(duplicate.commands.is_empty() && duplicate.native_actions.is_empty());
    }

    #[test]
    fn ooxml_held_end_previous_and_unavailable_agent_do_not_create_blind_next() {
        let (mut c, now) = ooxml_group(false);
        let mut id = 2000;
        let mut next = || { id += 1; id };
        for (effect, outcome) in [
            (201, NavigationOutcome::Held),
            (202, NavigationOutcome::EndOfShow),
        ] {
            c.begin_local_navigation(effect, crate::playback::PlaybackNavAction::Next, 7, now, &mut next)
                .unwrap();
            let plan = c.complete_local_navigation(
                semantic_outcome(
                    effect,
                    crate::playback::PlaybackNavAction::Next,
                    outcome,
                    semantic_position(1, 0, false),
                    semantic_position(1, 0, false),
                ),
                now,
                &mut next,
            ).unwrap();
            assert!(plan.native_actions.is_empty() && plan.commands.is_empty());
            assert!(!c.active().unwrap().closing);
        }

        c.on_status("native", &status_click(10, 1, 1, 1, 0, 2), now);
        c.begin_local_navigation(203, crate::playback::PlaybackNavAction::Previous, 7, now, &mut next)
            .unwrap();
        let previous = c.complete_local_navigation(
            semantic_outcome(
                203,
                crate::playback::PlaybackNavAction::Previous,
                NavigationOutcome::PreviousStep,
                semantic_position(1, 1, false),
                semantic_position(1, 0, false),
            ),
            now,
            &mut next,
        ).unwrap();
        assert_eq!(previous.native_actions.len(), 1);
        assert_eq!(previous.native_actions[0].action, presentator_fleet::protocol::NativeAction::Previous);

        c.active.as_mut().unwrap().participants.get_mut("native").unwrap().online = false;
        c.begin_local_navigation(204, crate::playback::PlaybackNavAction::Next, 7, now, &mut next)
            .unwrap();
        let unavailable = c.complete_local_navigation(
            semantic_outcome(
                204,
                crate::playback::PlaybackNavAction::Next,
                NavigationOutcome::AnimationStarted,
                semantic_position(1, 0, false),
                semantic_position(1, 1, true),
            ),
            now,
            &mut next,
        ).unwrap();
        assert!(unavailable.native_actions.is_empty());
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(1));
        assert_eq!(
            c.active().unwrap().last_navigation.as_ref().unwrap().synchronization,
            NavigationSynchronization::Unconfirmed
        );
    }

    #[test]
    fn stale_playing_does_not_reactivate_closed_ooxml_generation() {
        let (mut c, now) = ooxml_group(false);
        let closing = crate::playback::LocalEngineObservation {
            group_id: 1,
            material_sha256: file().sha256,
            generation: EngineGeneration(7),
            kind: EngineKind::OoxmlPowerPoint,
            phase: crate::playback::PlaybackPhase::Closing,
            position: None,
            video: None,
            authority_epoch: 0,
        };
        c.observe_local_engine(closing.clone(), now);
        c.observe_local_engine(
            crate::playback::LocalEngineObservation {
                phase: crate::playback::PlaybackPhase::Idle,
                ..closing.clone()
            },
            now,
        );
        c.observe_local_engine(
            crate::playback::LocalEngineObservation {
                phase: crate::playback::PlaybackPhase::Active,
                position: Some(PlaybackPosition {
                    slide: Some(1),
                    click: Some(1),
                    click_count: Some(1),
                }),
                ..closing
            },
            now,
        );
        let active = c.active().unwrap();
        assert_eq!(active.local_engine_phase, crate::playback::PlaybackPhase::Idle);
        assert!(active.operator_observed.is_none());
    }

    #[test]
    fn native_same_click_reports_visual_phase_unknown() {
        let (mut c, now) = ooxml_group(false);
        let mut id = 3000;
        let mut next = || { id += 1; id };
        c.begin_local_navigation(301, crate::playback::PlaybackNavAction::Next, 7, now, &mut next)
            .unwrap();
        let plan = c.complete_local_navigation(
            semantic_outcome(
                301,
                crate::playback::PlaybackNavAction::Next,
                NavigationOutcome::AnimationStarted,
                semantic_position(1, 0, false),
                semantic_position(1, 1, true),
            ),
            now,
            &mut next,
        ).unwrap();
        let operation = plan.native_actions[0].operation_id;
        c.on_status("native", &status_click(10, 1, 0, 1, operation, 2), now);
        assert_eq!(
            c.active().unwrap().last_navigation.as_ref().unwrap().synchronization,
            NavigationSynchronization::VisualPhaseUnknown
        );
    }


    #[test]
    fn ooxml_stale_identity_and_cancelled_intent_never_dispatch_native() {
        let (mut c, now) = ooxml_group(false);
        let mut id = 4000;
        let mut next = || { id += 1; id };
        c.begin_local_navigation(401, crate::playback::PlaybackNavAction::Next, 7, now, &mut next)
            .unwrap();
        let mut stale = semantic_outcome(
            401,
            crate::playback::PlaybackNavAction::Next,
            NavigationOutcome::AnimationStarted,
            semantic_position(1, 0, false),
            semantic_position(1, 1, true),
        );
        stale.engine_generation = 8;
        let plan = c.complete_local_navigation(stale.clone(), now, &mut next).unwrap();
        assert!(plan.native_actions.is_empty() && plan.commands.is_empty());
        stale.authority_epoch = 1;
        let plan = c.complete_local_navigation(stale, now, &mut next).unwrap();
        assert!(plan.native_actions.is_empty() && plan.commands.is_empty());
        c.cancel_local_navigation(401, NavigationOutcome::Cancelled);
        let late = c.complete_local_navigation(
            semantic_outcome(
                401,
                crate::playback::PlaybackNavAction::Next,
                NavigationOutcome::AnimationStarted,
                semantic_position(1, 0, false),
                semantic_position(1, 1, true),
            ),
            now,
            &mut next,
        ).unwrap();
        assert!(late.native_actions.is_empty() && late.commands.is_empty());
        assert_eq!(
            c.active().unwrap().last_navigation.as_ref().unwrap().outcome,
            NavigationOutcome::Cancelled
        );
    }

    #[test]
    fn ooxml_goto_uses_observed_absolute_slide_without_replaying_old_intent() {
        let (mut c, now) = ooxml_group(true);
        let mut id = 5000;
        let mut next = || { id += 1; id };
        c.begin_local_navigation(501, crate::playback::PlaybackNavAction::Next, 7, now, &mut next)
            .unwrap();
        let started = c.complete_local_navigation(
            semantic_outcome(
                501,
                crate::playback::PlaybackNavAction::Next,
                NavigationOutcome::AnimationStarted,
                semantic_position(1, 0, false),
                semantic_position(1, 1, true),
            ),
            now,
            &mut next,
        ).unwrap();
        c.on_status(
            "native",
            &status_click(10, 1, 1, 1, started.native_actions[0].operation_id, 2),
            now,
        );
        c.begin_local_navigation(
            502,
            crate::playback::PlaybackNavAction::GoTo(2),
            7,
            now,
            &mut next,
        ).unwrap();
        let goto = c.complete_local_navigation(
            semantic_outcome(
                502,
                crate::playback::PlaybackNavAction::GoTo(2),
                NavigationOutcome::SlideChanged,
                semantic_position(1, 1, true),
                semantic_position(2, 0, false),
            ),
            now,
            &mut next,
        ).unwrap();
        assert_eq!(goto.native_actions.len(), 0);
        assert_eq!(goto.commands.len(), 2);
        assert!(goto.commands.iter().all(|command| {
            command.position == ShowPosition::Indexed(2)
                && (command.agent_id != "second_pse" || command.click_index.is_none())
        }));
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(2));
    }


    fn hyperlink_region(slide: u32) -> presentator_core::interactive::InteractiveRegionId {
        presentator_core::interactive::InteractiveRegionId {
            presentation_sha256: file().sha256,
            slide_id: 255 + slide,
            slide_number: slide,
            shape_id: 7,
            action: presentator_core::interactive::HyperlinkActionIdentity {
                relationship_id: Some("rIdLink".into()),
                action: "ppaction://hlinksldjump".into(),
                trigger: presentator_core::interactive::HyperlinkTrigger::Click,
                text: None,
                occurrence: 0,
            },
        }
    }

    #[test]
    fn operator_hyperlink_uses_existing_absolute_fifo_and_native_second_pse_dispatch() {
        let (mut c, now) = ooxml_group(true);
        let mut id = 70_000;
        let next = &mut || { id += 1; id };
        let operation = c.begin_operator_hyperlink(
            701,
            "activation-1".into(),
            hyperlink_region(1),
            7,
            1,
            10,
            0,
            1,
            2,
            false,
            now,
            next,
        ).unwrap();
        let second = c.begin_operator_hyperlink(
            702,
            "activation-2".into(),
            hyperlink_region(1),
            7,
            1,
            10,
            0,
            1,
            2,
            false,
            now,
            next,
        ).unwrap();
        assert_ne!(operation, second);
        assert_eq!(c.active().unwrap().local_navigation.len(), 2);
        let plan = c.complete_local_navigation(
            semantic_outcome(
                701,
                crate::playback::PlaybackNavAction::GoTo(2),
                NavigationOutcome::SlideChanged,
                semantic_position(1, 0, false),
                semantic_position(2, 0, false),
            ),
            now,
            next,
        ).unwrap();
        assert_eq!(plan.native_actions.len(), 0);
        assert_eq!(plan.commands.len(), 2);
        assert!(plan.commands.iter().all(|command| {
            command.position == ShowPosition::Indexed(2)
                && command.click_index.is_none()
        }));
        assert_eq!(c.active().unwrap().last_navigation.as_ref().unwrap().operation_id, operation);
        assert_eq!(c.active().unwrap().local_navigation.len(), 1);
    }

    #[test]
    fn hyperlink_rejects_stale_source_show_material_and_generation() {
        let (mut c, now) = ooxml_group(false);
        let mut id = 71_000;
        let next = &mut || { id += 1; id };
        for (source, show, generation, region) in [
            (2, 10, 7, hyperlink_region(1)),
            (1, 20, 7, hyperlink_region(1)),
            (1, 10, 8, hyperlink_region(1)),
            (1, 10, 7, hyperlink_region(2)),
        ] {
            assert!(c.begin_operator_hyperlink(
                801,
                "stale-activation".into(),
                region,
                generation,
                1,
                show,
                0,
                source,
                2,
                false,
                now,
                next,
            ).is_err());
        }
        let mut wrong_material = hyperlink_region(1);
        wrong_material.presentation_sha256 = other_file().sha256;
        assert!(c.begin_operator_hyperlink(
            801,
            "wrong-material".into(),
            wrong_material,
            7,
            1,
            10,
            0,
            1,
            2,
            false,
            now,
            next,
        ).is_err());
        assert!(c.active().unwrap().local_navigation.is_empty());
        assert!(c.active().unwrap().current_navigation.is_none());
    }
