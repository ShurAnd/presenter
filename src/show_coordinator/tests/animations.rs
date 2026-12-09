use super::*;

    #[test]
    fn stage672_steps_follow_three_click_animations_and_slide_boundaries() {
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
    fn stage672_direct_goto_resets_animation_and_mixed_raster_gets_slide_only() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        let mut modes = BTreeMap::new();
        modes.insert("b".to_string(), DisplayMode::Raster);
        c.start_with_modes(
            1,
            file(),
            vec![seed("a", 10), seed("b", 20)],
            &modes
        );
        enable_animation(&mut c, &["a"]);
        c.on_status("a", &status_click(10, 2, 0, 3, 0, 1), now);
        c.on_status("b", &raster_status(20, 2, 0, 1), now);
        let mut id = 6800;
        let mut next = || {
            id += 1;
            id
        };
        let step = c.next(now, &mut next).unwrap();
        assert_eq!(step.commands.len(), 1, "Raster не двигается внутри слайда");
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
        c.on_status("b", &raster_status(20, 4, 0, 10), now);
        let active = c.active().unwrap();
        // Raster не считается рассинхронизированным из-за отсутствия шагов.
        assert_ne!(active.participants["b"].state_in_group(active), SlideSyncState::OutOfSync);
    }

    #[test]
    fn stage898_group_native_buttons_follow_animation_steps_on_boundaries() {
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
    fn stage898_group_single_slide_and_unknown_step_are_not_zero() {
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
    fn stage898_group_pending_target_prevents_skipping_animations() {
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
    fn stage672_missing_animation_data_waits_instead_of_skipping_slide() {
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
    fn stage664_native_action_is_not_a_click_target_and_updates_authority() {
        use crate::fleet::protocol::NativeAction;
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

        // Новое действие с тем же ClickIndex не становится Noop и снова
        // формирует отдельные команды.
        let second = c.native_action(NativeAction::Next, now, &mut next).unwrap();
        assert_eq!(second.native_actions.len(), 2);
        assert_ne!(second.native_actions[0].operation_id, op_a);
        assert_ne!(second.native_actions[1].operation_id, op_b);

        // Фактическая телеметрия авторитетного Native-участника обновляет
        // групповую цель; это не является новой командой.
        let mut actual = status(10, 2, op_b, 2);
        actual.operation_id = second
            .native_actions
            .iter()
            .find(|command| command.agent_id == "a")
            .unwrap()
            .operation_id;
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
            vec![seed("native", 10), seed("raster", 20), seed("old", 30)],
            &BTreeMap::from([("raster".to_string(), DisplayMode::Raster)])
        );
        c.update_slide_animation_capability("native", true);
        c.update_absolute_click_capability("native", true);
        c.active.as_mut().unwrap().target_slide = ShowPosition::Indexed(2);
        c.active.as_mut().unwrap().target_click = Some(3);
        c.active.as_mut().unwrap().target_click_count = Some(3);
        c.on_status("native", &status_click(10, 2, 1, 3, 0, 1), now);
        c.on_status("raster", &raster_status(20, 1, 0, 1), now);
        c.on_status("old", &status_click(30, 1, 0, 3, 0, 1), now);
        let mut id = 500;
        let mut next = || { id += 1; id };
        let sync = c.synchronize(now, &mut next).unwrap();
        assert_eq!(sync.commands.len(), 3);
        let native = sync.commands.iter().find(|command| command.agent_id == "native").unwrap();
        assert_eq!(native.position, ShowPosition::Indexed(2));
        assert_eq!(native.click_index, Some(3), "Native корректирует шаг");
        assert!(native.absolute_click, "коррекция шага абсолютная");
        let raster = sync.commands.iter().find(|command| command.agent_id == "raster").unwrap();
        assert_eq!(raster.position, ShowPosition::Indexed(2));
        assert_eq!(raster.click_index, None, "Raster получает только слайд");
        assert!(!raster.absolute_click);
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
    fn stage674_partial_animation_capability_does_not_block_native_steps() {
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
    fn stage88_11_repeated_click_does_not_create_competing_operation() {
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
            ("b".to_string(), DisplayMode::Raster),
        ]);
        c.start_with_modes(
            1,
            file(),
            vec![seed("a", 10), seed("b", 20)],
            &modes,
        );
        enable_animation(&mut c, &["a"]);
        c.on_status("a", &status_click(10, 1, 0, 2, 0, 1), now);
        c.on_status("b", &raster_status(20, 1, 0, 1), now);
        let mut id = 86_000;
        let mut next = || {
            id += 1;
            id
        };
        let plan = c.next(now, &mut next).unwrap();
        assert_eq!(plan.commands.len(), 1, "Raster не получает шаг анимации");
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
