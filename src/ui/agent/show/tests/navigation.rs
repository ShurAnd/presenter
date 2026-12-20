use super::*;

    #[test]
    fn agent_animation_analysis_is_bound_to_verified_sha() {
        let mut show = empty_show();
        let file = file("agent-map.pptx", 'a');
        let sha = file.sha256.clone();
        show.current = Some(AgentPresentation::new(
            1,
            10,
            1,
            MaterialKind::PowerPoint,
            file,
            false,
        ));
        show.animation_analysis_sha = Some(sha.clone());
        let (tx, rx) = std::sync::mpsc::channel();
        show.animation_analysis_rx = Some(rx);
        let analysis = crate::materials::pptx_analysis::PptxAnalysis {
            slide_count: 4,
            animation_slides: [2u32].into_iter().collect(),
            ..Default::default()
        };
        tx.send((sha.clone(), Ok(analysis))).unwrap();
        show.poll_animation_analysis();
        let ready = show.animation_analysis.as_ref().expect("карта принята");
        assert_eq!(ready.slide_count, 4);
        assert!(ready.animation_slides.contains(&2));

        // Запоздавший анализ другого SHA не заменяет текущую карту.
        let (tx, rx) = std::sync::mpsc::channel();
        show.animation_analysis_rx = Some(rx);
        tx.send((
            "b".repeat(64),
            Ok(crate::materials::pptx_analysis::PptxAnalysis {
                slide_count: 99,
                ..Default::default()
            }),
        ))
        .unwrap();
        show.poll_animation_analysis();
        assert_eq!(show.animation_analysis.as_ref().unwrap().slide_count, 4);
    }

    #[test]
    fn background_double_click_uses_same_close_path_and_clock_stays() {
        let mut show = empty_show();
        show.scene = Some(SceneState {
            kind: SceneKind::Background,
            timer: None,
            revision: 9,
        });
        show.scene_revision = 9;
        show.stage_visible = true;
        show.close_background_scene();
        assert!(!show.stage_visible);
        assert!(show.scene_closed_notice.take().is_some());

        // Фон после удалённого Close может не иметь SceneState — это тот же
        // самостоятельный фон для двойного Escape/щелчка.
        let mut plain = empty_show();
        plain.stage_visible = true;
        plain.esc();
        plain.esc();
        assert!(!plain.stage_visible);
        assert!(plain.scene_closed_notice.take().is_some());

        let mut clock = empty_show();
        clock.scene = Some(SceneState {
            kind: SceneKind::Clock,
            timer: None,
            revision: 10,
        });
        clock.scene_revision = 10;
        clock.stage_visible = true;
        assert!(!clock.background_scene_active());
        clock.esc();
        clock.esc();
        assert!(clock.stage_visible, "часы не закрываются двойным Escape");
        assert!(clock.scene.is_some());

        let timer = crate::fleet::protocol::SceneTimer {
            countdown: false,
            total: 10,
            elapsed_ms: 0,
            running: false,
            revision: 11,
        };
        clock.scene = Some(SceneState {
            kind: SceneKind::Timer,
            timer: Some(timer),
            revision: 11,
        });
        clock.scene_revision = 11;
        clock.esc_at = None;
        clock.esc();
        clock.esc();
        assert!(clock.stage_visible, "таймер сохраняет прежнее поведение");
    }

    #[test]
    fn replacement_tracks_previous_show_until_confirmed_closed() {
        let mut show = empty_show();
        let mut a = current(1, 10, file("a.pptx", 'a'));
        a.open_started = true;
        a.file = file("a.pptx", 'a');
        show.current = Some(a);
        show.status.operation_id = 1;
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Shown;

        test_open(&mut show, 2, 11, file("b.pptx", 'b'));
        assert!(show.finishing.is_some(), "A остаётся учтённым до подтверждённого закрытия");
        assert_eq!(show.current.as_ref().map(|c| c.show_id), Some(11));
        assert!(show.is_active());
        // B не запускается COM, пока A не освобождён.
        assert!(!show.current.as_ref().unwrap().open_started);

        show.ppt_event(10, ppt::PptEvent::Closed);
        assert!(show.finishing.is_none());
        assert_eq!(show.current.as_ref().map(|c| c.show_id), Some(11));
        assert_eq!(show.status.phase, PresentationPhase::Preparing);
    }

    #[test]
    fn closing_preparing_replacement_keeps_previous_closing_state() {
        let mut show = empty_show();
        let mut a = current(1, 10, file("a.pptx", 'a'));
        a.open_started = true;
        a.closing = true;
        a.close_operation = 1;
        show.finishing = Some(a);
        show.current = Some(current(2, 11, file("b.pptx", 'b')));
        show.status.operation_id = 2;
        show.status.show_id = 11;
        show.status.phase = PresentationPhase::Preparing;

        show.close(3, 11);
        assert!(show.current.is_none(), "B без COM можно снять сразу");
        assert!(show.finishing.is_some(), "ресурсы A не освобождаются закрытием B");
        assert_eq!(show.status.phase, PresentationPhase::Closing, "нельзя показывать ложный Idle");
        show.ppt_event(10, ppt::PptEvent::Closed);
        assert_eq!(show.status.phase, PresentationPhase::Idle);
        assert_eq!(show.status.operation_id, 3, "Close B подтверждается после полного освобождения A");
    }

    #[test]
    fn actual_slide_is_not_invented_and_state_sequence_is_monotonic() {
        let mut show = empty_show();
        assert_eq!(show.status.current_slide, None);
        show.status.state_seq = 9;
        assert!(show.take_dirty());
        assert_eq!(show.status.state_seq, 10);
        show.current = Some(current(1, 10, file("a.pptx", 'a')));
        show.update_position(10, 3, 12);
        assert_eq!(show.status.current_slide, Some(3));
        assert_eq!(show.status.total_slides, Some(12));
    }

    #[test]
    fn goto_confirmation_requires_actual_target_and_explicit_com_completion() {
        let mut show = empty_show();
        show.current = Some(current(1, 10, file("a.pptx", 'a')));
        let request = GotoRequest { operation_id: 44, show_id: 10, slide: 5, click: None, absolute: false };
        show.goto_in_flight = Some(GotoFlight {
            request_id: request.operation_id,
            request,
            com_gen: 10,
            started_click: None,
            deadline: Instant::now() + GOTO_CONFIRM_TIMEOUT,
        });
        show.update_position(10, 4, 10);
        assert!(show.goto_in_flight.is_some());
        show.update_position(10, 5, 10);
        assert!(show.goto_in_flight.is_some(), "позиция не отменяет выполняющийся COM-вызов");
        show.goto_completed(10, 44, Ok(()));
        assert!(show.goto_in_flight.is_none());
        assert_eq!(show.status.operation_id, 44);
        assert_eq!(show.status.error, None);
    }

    #[test]
    fn animation_target_continues_one_step_after_partial_goto() {
        let mut show = empty_show();
        let mut presentation = current(10, 10, file("a.pptx", 'a'));
        presentation.phase = crate::PptPhase::Shown;
        show.current = Some(presentation);
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Shown;
        show.status.current_slide = Some(2);
        show.status.click_index = Some(0);
        show.status.click_count = Some(3);
        let request = GotoRequest {
            operation_id: 44,
            show_id: 10,
            slide: 2,
            click: Some(2),
            absolute: false,
        };
        show.goto_in_flight = Some(GotoFlight {
            request_id: request.operation_id,
            request,
            com_gen: 10,
            started_click: None,
            deadline: Instant::now() + GOTO_CONFIRM_TIMEOUT,
        });
        show.status.click_index = Some(1);
        show.goto_completed(10, 44, Ok(()));
        assert_eq!(
            show.desired_goto.map(|request| request.click),
            Some(Some(2)),
            "промежуточный шаг не заменяет конечную цель 2"
        );
        assert!(show.status.error.is_none());
    }

    #[test]
    fn animation_sequence_preserves_final_target_until_click_4() {
        let mut show = empty_show();
        let mut presentation = current(10, 10, file("a.pptx", 'a'));
        presentation.phase = crate::PptPhase::Shown;
        show.current = Some(presentation);
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Shown;
        show.status.current_slide = Some(2);
        show.status.click_count = Some(4);
        let request = GotoRequest {
            operation_id: 44,
            show_id: 10,
            slide: 2,
            click: Some(4),
            absolute: false,
        };
        for actual in 1..=4 {
            show.goto_in_flight = Some(GotoFlight {
                request_id: 44,
                request,
                com_gen: 10,
                started_click: Some(actual - 1),
                deadline: Instant::now() + GOTO_CONFIRM_TIMEOUT,
            });
            show.status.click_index = Some(actual);
            show.goto_completed(10, 44, Ok(()));
            if actual < 4 {
                assert_eq!(
                    show.desired_goto.map(|request| request.click),
                    Some(Some(4)),
                    "конечная цель 4 сохраняется после шага {actual}"
                );
                assert!(show.status.error.is_none());
            }
        }
        assert_eq!(show.desired_goto, None, "цель 4 достигнута и подтверждена");
        assert!(show.status.error.is_none());
    }

    #[test]
    fn controller_five_rapid_next_preserve_animation_steps_before_next_slide() {
        let commands = five_rapid_next_commands();
        assert_eq!(commands.len(), 5, "каждый быстрый Next доставлен отдельно");
        let sequence: Vec<(u32, Option<i32>)> = commands
            .iter()
            .map(|command| command.position.index().unwrap())
            .zip(commands.iter().map(|command| command.click_index))
            .collect();
        assert_eq!(
            sequence,
            vec![
                (5, Some(1)),
                (5, Some(2)),
                (5, Some(3)),
                (5, Some(4)),
                (6, Some(0)),
            ],
            "Controller не должен превращать пять Next в один переход на слайд 6"
        );

        let mut show = empty_show();
        let mut presentation = current(10, 10, file("a.pptx", 'a'));
        presentation.phase = crate::PptPhase::Shown;
        show.current = Some(presentation);
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Shown;
        show.status.current_slide = Some(5);
        show.status.total_slides = Some(10);
        show.status.click_index = Some(0);
        show.status.click_count = Some(4);
        let mut backend = RecordingStepBackend::new(5, 0, 4);
        // Все команды приходят раньше, чем Agent успевает выполнить первую:
        // именно этот сценарий терял анимации до FIX №6.5.
        for command in &commands {
            let request = GotoRequest {
                operation_id: command.operation_id,
                show_id: command.show_id,
                slide: command.position.index().unwrap(),
                click: command.click_index,
                absolute: command.absolute_click,
            };
            assert_eq!(
                show.accept_goto_request(request),
                GotoAccept::Accepted,
                "намерение оператора должно быть принято"
            );
        }
        let mut guard = 0;
        while show.desired_goto.is_some() || show.goto_in_flight.is_some() || show.goto_sequence.len() > 0 {
            guard += 1;
            assert!(guard < 100, "последовательность не должна зависнуть");
            if show.goto_in_flight.is_none() {
                let request = show.desired_goto.take().expect("есть следующая цель");
                let request_id = show.next_goto_request_id();
                backend.request_ids.push(request_id);
                let started = show.status.click_index;
                backend.apply(request).expect("тестовый COM шаг");
                show.status.current_slide = Some(backend.slide as u32);
                show.status.click_index = backend.click;
                show.status.click_count = backend.count;
                show.goto_in_flight = Some(GotoFlight {
                    request,
                    request_id,
                    com_gen: 10,
                    started_click: started,
                    deadline: Instant::now() + GOTO_CONFIRM_TIMEOUT,
                });
                show.goto_completed(10, request_id, Ok(()));
            }
        }
        assert_eq!(
            backend.calls,
            vec![
                ppt::StepPlan::Next(1),
                ppt::StepPlan::Next(1),
                ppt::StepPlan::Next(1),
                ppt::StepPlan::Next(1),
                ppt::StepPlan::GotoSlide { slide: 6 },
            ],
            "фактическая последовательность: четыре шага слайда 5, затем слайд 6"
        );
        let mut unique = backend.request_ids.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(
            unique.len(),
            backend.request_ids.len(),
            "каждый COM-вызов имеет отдельный внутренний request_id"
        );
        assert_eq!(backend.slide, 6);
        assert_eq!(backend.click, Some(0));
        assert_eq!(show.status.current_slide, Some(6));
        assert_eq!(show.status.click_index, Some(0));
        assert!(show.status.error.is_none());
    }

    #[test]
    fn animation_sequence_stops_after_no_progress_without_absolute_jump() {
        let mut show = empty_show();
        let mut presentation = current(10, 10, file("a.pptx", 'a'));
        presentation.phase = crate::PptPhase::Shown;
        show.current = Some(presentation);
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Shown;
        show.status.current_slide = Some(2);
        show.status.click_index = Some(1);
        show.status.click_count = Some(4);
        let request = GotoRequest {
            operation_id: 44,
            show_id: 10,
            slide: 2,
            click: Some(4),
            absolute: false,
        };
        show.goto_in_flight = Some(GotoFlight {
            request_id: request.operation_id,
            request,
            com_gen: 10,
            started_click: Some(1),
            deadline: Instant::now() + GOTO_CONFIRM_TIMEOUT,
        });
        show.goto_completed(10, 44, Ok(()));
        assert_eq!(show.desired_goto, None);
        assert!(show
            .status
            .error
            .as_deref()
            .is_some_and(|error| error.contains("не изменил ClickIndex")));
    }

    #[test]
    fn click_status_matches_absolute_step_without_fake_zero() {
        let mut show = empty_show();
        let file = file("deck.pptx", 'a');
        show.current = Some(current(1, 10, file.clone()));
        show.status.show_id = 10;
        show.status.file = Some(file);
        show.status.phase = PresentationPhase::Shown;
        show.update_click(10, 2, Some(1), Some(3));
        assert_eq!(show.status.current_slide, Some(2));
        assert_eq!(show.status.click_index, Some(1));
        assert_eq!(show.status.click_count, Some(3));
        let request = GotoRequest {
            operation_id: 7,
            show_id: 10,
            slide: 2,
            click: Some(1), absolute: false };
        assert!(show.goto_matches_status(&request));
        let wrong = GotoRequest {
            click: Some(2),
            ..request };
        assert!(!show.goto_matches_status(&wrong));
        let after_all = GotoRequest {
            click: Some(-2),
            ..request };
        assert!(!show.goto_matches_status(&after_all));
        show.update_click(10, 2, Some(3), Some(3));
        assert!(show.goto_matches_status(&after_all));
        // Служебное отрицательное значение не превращается в шаг 0.
        show.update_click(10, 2, None, Some(3));
        assert_eq!(show.status.click_index, None);
        assert!(!show.goto_matches_status(&GotoRequest {
            click: Some(0),
            ..request }));
    }

    #[test]
    fn chairman_navigation_is_emitted_only_for_independent_native_change() {
        let mut show = empty_show();
        let file = file("a.pptx", 'a');
        show.current = Some(current(1, 10, file.clone()));
        show.status.show_id = 10;
        show.status.file = Some(file.clone());
        show.status.phase = PresentationPhase::Shown;
        show.status.current_slide = Some(1);
        let authority = ChairmanAuthorityState {
            show_id: 10,
            presentation_sha256: file.sha256.clone(),
            authority_epoch: 5,
        };
        show.apply_chairman_update(1, Some(authority.clone()));
        let ack = show.take_chairman_ack().expect("ack применения");
        assert!(ack.applied);
        assert_eq!(ack.slide, Some(1));
        assert_eq!(ack.state, Some(authority));
        show.update_position(10, 2, 10);
        let event = show.chairman_navigation().expect("событие позиции");
        assert_eq!(event.show_id, 10);
        assert_eq!(event.slide, 2);
        assert_eq!(event.authority_epoch, 5);
        assert_eq!(event.sequence, 1);
        show.confirm_chairman_navigation(event.sequence);
        show.update_position(10, 2, 10);
        assert!(show.chairman_navigation().is_none(), "повтор позиции не событие");
        show.update_position(10, 7, 10);
        let event = show.chairman_navigation().expect("последняя позиция");
        assert_eq!(event.slide, 7);
        assert_eq!(event.sequence, 2);
        show.confirm_chairman_navigation(event.sequence);
        show.apply_chairman_update(2, None);
        assert!(show.take_chairman_ack().is_some_and(|ack| ack.applied && ack.state.is_none()));
        show.update_position(10, 8, 10);
        assert!(show.chairman_navigation().is_none(), "после отзыва событий нет");
    }

    #[test]
    fn chairman_click_step_emits_event_without_slide_change() {
        let mut show = empty_show();
        let file = file("a.pptx", 'a');
        show.current = Some(current(1, 10, file.clone()));
        show.status.show_id = 10;
        show.status.file = Some(file.clone());
        show.status.phase = PresentationPhase::Shown;
        show.status.current_slide = Some(1);
        show.status.click_index = Some(0);
        show.status.click_count = Some(3);
        show.apply_chairman_update(1, Some(ChairmanAuthorityState {
            show_id: 10,
            presentation_sha256: file.sha256,
            authority_epoch: 5,
        }));
        assert!(show.chairman_navigation().is_none(), "исходный шаг не событие");
        show.update_click(10, 1, Some(1), Some(3));
        let event = show.chairman_navigation().expect("шаг без смены слайда");
        assert_eq!(event.slide, 1);
        assert_eq!(event.click_index, Some(1));
        assert_eq!(event.click_count, Some(3));
        let sequence = event.sequence;
        show.confirm_chairman_navigation(sequence);
        show.update_click(10, 1, Some(1), Some(3));
        assert!(
            show.chairman_navigation().is_none(),
            "повтор того же шага не создаёт событие"
        );
    }

    #[test]
    fn chairman_media_command_requires_current_slide_shape_and_authority() {
        let mut show = empty_show();
        let file = file("a.pptx", 'a');
        show.current = Some(current(1, 10, file.clone()));
        show.status.show_id = 10;
        show.status.file = Some(file.clone());
        show.status.phase = PresentationPhase::Shown;
        show.status.current_slide = Some(1);
        show.status.media = Some(vec![MediaObjectStatus {
            shape_id: 5,
            name: "video".into(),
            video: true,
            state: Some(MediaPlaybackState::Playing),
            position: Some(1),
            duration: Some(10),
            muted: None,
            rect: [0.0; 4]
        }]);
        assert!(show.chairman_media_command(5, MediaControl::Pause).is_err());
        show.apply_chairman_update(1, Some(ChairmanAuthorityState {
            show_id: 10,
            presentation_sha256: file.sha256,
            authority_epoch: 5,
        }));
        let command = show
            .chairman_media_command(5, MediaControl::Pause)
            .expect("authority + shape");
        assert_eq!(command.show_id, 10);
        assert_eq!(command.slide, 1);
        assert_eq!(command.shape_id, 5);
        assert_eq!(command.control, MediaControl::Pause);
        assert_eq!(command.sequence, 1);
        assert_eq!(
            show.chairman_media_command(5, MediaControl::Stop)
                .unwrap()
                .sequence,
            2
        );
        assert!(show.chairman_media_command(6, MediaControl::Play).is_err());
        show.clear_chairman_authority();
        assert!(show.chairman_media_command(5, MediaControl::Play).is_err());
    }

    #[test]
    fn chairman_navigation_coalesces_to_last_position_until_confirmed() {
        let mut show = empty_show();
        let file = file("a.pptx", 'a');
        show.current = Some(current(1, 10, file.clone()));
        show.status.show_id = 10;
        show.status.file = Some(file.clone());
        show.status.phase = PresentationPhase::Shown;
        show.status.current_slide = Some(1);
        show.apply_chairman_update(1, Some(ChairmanAuthorityState {
            show_id: 10,
            presentation_sha256: file.sha256,
            authority_epoch: 5,
        }));
        show.update_position(10, 3, 10);
        show.update_position(10, 9, 10);
        show.update_position(10, 4, 10);
        let event = show.chairman_navigation().expect("только последняя позиция");
        assert_eq!(event.slide, 4);
        assert_eq!(event.sequence, 3);
        // Новое изменение до подтверждения заменяет событие.
        show.update_position(10, 6, 10);
        assert_eq!(show.chairman_navigation().map(|event| event.slide), Some(6));
        show.confirm_chairman_navigation(3);
        assert!(show.chairman_navigation().is_some(), "старый sequence не очищает новое");
        show.confirm_chairman_navigation(4);
        assert!(show.chairman_navigation().is_none());
    }

    #[test]
    fn finishing_runtime_pos_does_not_change_current_runtime_or_navigation() {
        let mut show = empty_show();
        let file = file("a.pptx", 'a');
        show.current = Some(current(1, 10, file.clone()));
        let mut finishing = current(2, 20, file.clone());
        finishing.com_gen = 20;
        show.finishing = Some(finishing);
        show.status.show_id = 10;
        show.status.file = Some(file.clone());
        show.status.phase = PresentationPhase::Shown;
        show.status.current_slide = Some(4);
        show.apply_chairman_update(1, Some(ChairmanAuthorityState {
            show_id: 10,
            presentation_sha256: file.sha256,
            authority_epoch: 5,
        }));
        show.update_position(20, 9, 10);
        assert_eq!(show.status.current_slide, Some(4), "finishing Pos не меняет позицию");
        assert!(show.chairman_navigation().is_none());
    }

    #[test]
    fn s29_chairman_input_after_player_change_uses_only_new_identity() {
        let mut show = empty_show();
        let old_file = file("a.pptx", 'a');
        show.current = Some(current(1, 10, old_file.clone()));
        show.status.show_id = 10;
        show.status.file = Some(old_file.clone());
        show.status.phase = PresentationPhase::Shown;
        show.status.current_slide = Some(4);
        show.apply_chairman_update(1, Some(ChairmanAuthorityState {
            show_id: 10,
            presentation_sha256: old_file.sha256,
            authority_epoch: 5,
        }));
        show.update_position(10, 5, 10);
        assert!(show.chairman_navigation().is_some());

        let new_file = file("b.pptx", 'b');
        let mut replacement = current(2, 20, new_file.clone());
        replacement.com_gen = 20;
        show.current = Some(replacement);
        show.status.show_id = 20;
        show.status.file = Some(new_file.clone());
        show.status.current_slide = Some(1);
        show.apply_chairman_update(2, Some(ChairmanAuthorityState {
            show_id: 20,
            presentation_sha256: new_file.sha256,
            authority_epoch: 6,
        }));
        show.update_position(10, 9, 10);
        assert!(show.chairman_navigation().is_none(), "старый player не создаёт Chairman intent");
        show.update_position(20, 2, 20);
        let event = show.chairman_navigation().expect("новый Chairman keyboard input");
        assert_eq!(event.show_id, 20);
        assert_eq!(event.slide, 2);
        assert_eq!(event.authority_epoch, 6);
    }

    #[test]
    fn controller_goto_is_not_reported_as_chairman_navigation() {
        let mut show = empty_show();
        let file = file("a.pptx", 'a');
        show.current = Some(current(1, 10, file.clone()));
        show.status.show_id = 10;
        show.status.file = Some(file.clone());
        show.status.phase = PresentationPhase::Shown;
        show.status.current_slide = Some(1);
        show.apply_chairman_update(1, Some(ChairmanAuthorityState {
            show_id: 10,
            presentation_sha256: file.sha256.clone(),
            authority_epoch: 3,
        }));
        let request = GotoRequest { operation_id: 44, show_id: 10, slide: 5, click: None, absolute: false };
        show.desired_goto = Some(request);
        show.update_position(10, 5, 10);
        assert!(show.chairman_navigation().is_none(), "команда Controller не событие");
        show.goto_in_flight = Some(GotoFlight {
            request_id: request.operation_id,
            request,
            com_gen: 10,
            started_click: None,
            deadline: Instant::now() + GOTO_CONFIRM_TIMEOUT,
        });
        show.goto_completed(10, 44, Ok(()));
        show.update_position(10, 5, 10);
        assert!(show.chairman_navigation().is_none(), "поздний Pos команды подавлен");
        show.update_position(10, 6, 10);
        let event = show.chairman_navigation().expect("после команды новая ручная навигация");
        assert_eq!(event.slide, 6);
    }

    #[test]
    fn chairman_navigation_requires_exact_show_and_material_identity() {
        let mut show = empty_show();
        let file = file("a.pptx", 'a');
        show.current = Some(current(1, 10, file.clone()));
        show.status.show_id = 10;
        show.status.file = Some(file);
        show.status.phase = PresentationPhase::Shown;
        show.status.current_slide = Some(1);
        show.apply_chairman_update(1, Some(ChairmanAuthorityState {
            show_id: 99,
            presentation_sha256: "b".repeat(64),
            authority_epoch: 1,
        }));
        show.update_position(10, 2, 10);
        assert!(show.chairman_navigation().is_none(), "чужой show/SHA не даёт события");
    }

    #[test]
    fn same_slide_goto_is_not_skipped_for_manual_sync() {
        let mut show = empty_show();
        let mut presentation = current(1, 10, file("a.pptx", 'a'));
        presentation.phase = crate::PptPhase::Shown;
        show.current = Some(presentation);
        show.status.phase = PresentationPhase::Shown;
        show.status.show_id = 10;
        show.status.current_slide = Some(1);
        show.desired_goto = Some(GotoRequest {
            operation_id: 45,
            show_id: 10,
            slide: 1,
            click: None,
            absolute: false,
        });
        show.poll_goto();
        assert!(
            show.desired_goto.is_none(),
            "GoTo должен быть отправлен в COM, а не пропущен по совпадению номера"
        );
        assert!(
            show.status.error.is_some(),
            "без запущенного моста попытка COM видна как ошибка, а не как успех"
        );
    }

    #[test]
    fn goto_timeout_marks_unconfirmed_without_releasing_com_flight() {
        let mut show = empty_show();
        show.current = Some(current(1, 10, file("a.pptx", 'a')));
        let request = GotoRequest { operation_id: 44, show_id: 10, slide: 5, click: None, absolute: false };
        show.goto_in_flight = Some(GotoFlight {
            request_id: request.operation_id,
            request,
            com_gen: 10,
            started_click: None,
            deadline: Instant::now() - Duration::from_secs(1),
        });
        show.poll_goto();
        assert!(show.goto_in_flight.is_some());
        assert!(show.status.error.as_deref().is_some_and(|error| error.contains("COM-вызов")));
        show.desired_goto = Some(GotoRequest { operation_id: 45, show_id: 10, slide: 6, click: None, absolute: false });
        show.poll_goto();
        assert_eq!(show.goto_in_flight.unwrap().request, request, "новый COM не запускается параллельно");
        show.goto_completed(10, 44, Ok(()));
        assert!(show.goto_in_flight.is_none());
        assert_eq!(show.desired_goto.unwrap().slide, 6, "после завершения остаётся только последняя цель");
    }

    #[test]
    fn stale_goto_completion_does_not_change_new_show_status() {
        let mut show = empty_show();
        show.current = Some(current(2, 20, file("b.pptx", 'b')));
        show.status.operation_id = 200;
        show.goto_in_flight = Some(GotoFlight {
            request_id: 44,
            request: GotoRequest { operation_id: 44, show_id: 10, slide: 5, click: None, absolute: false },
            com_gen: 10,
            started_click: None,
            deadline: Instant::now() + GOTO_CONFIRM_TIMEOUT,
        });
        show.goto_completed(10, 44, Ok(()));
        assert!(show.goto_in_flight.is_none());
        assert_eq!(show.status.operation_id, 200);
        assert_eq!(show.current.as_ref().unwrap().show_id, 20);
    }

    #[test]
    fn close_of_other_show_does_not_cancel_new_navigation() {
        let mut show = empty_show();
        show.current = Some(current(2, 20, file("b.pptx", 'b')));
        show.desired_goto = Some(GotoRequest { operation_id: 45, show_id: 20, slide: 6, click: None, absolute: false });
        show.close(9, 10);
        assert_eq!(show.desired_goto.unwrap().show_id, 20);
        assert_eq!(show.current.as_ref().unwrap().show_id, 20);
    }


    #[test]
    fn controller_native_action_is_not_reported_as_chairman_navigation() {
        let mut show = empty_show();
        let file = file("a.pptx", 'a');
        show.current = Some(current(1, 10, file.clone()));
        show.status.show_id = 10;
        show.status.file = Some(file.clone());
        show.status.phase = PresentationPhase::Shown;
        show.status.current_slide = Some(1);
        show.apply_chairman_update(1, Some(ChairmanAuthorityState {
            show_id: 10,
            presentation_sha256: file.sha256,
            authority_epoch: 5,
        }));
        show.native_action_inflight.push_back(AgentNativeActionFlight {
            request_id: 1,
            operation_id: 42,
            show_id: 10,
            deadline: Instant::now() + Duration::from_secs(1),
            trigger: None,
        });
        show.update_position(10, 2, 42);
        assert!(show.chairman_navigation().is_none(), "ACK команды не становится новым Next");
        show.native_action_inflight.clear();
        show.update_position(10, 2, 42);
        assert!(show.chairman_navigation().is_none(), "baseline обновлён после команды");
        show.update_position(10, 3, 10);
        assert_eq!(show.chairman_navigation().map(|event| event.slide), Some(3));
    }


    #[test]
    fn chairman_native_inflight_does_not_claim_to_distinguish_simultaneous_input() {
        let mut show = empty_show();
        let file = file("a.pptx", 'a');
        show.current = Some(current(1, 10, file.clone()));
        show.status.show_id = 10;
        show.status.file = Some(file.clone());
        show.status.phase = PresentationPhase::Shown;
        show.status.current_slide = Some(1);
        show.status.click_index = Some(0);
        show.status.click_count = Some(3);
        show.apply_chairman_update(1, Some(ChairmanAuthorityState {
            show_id: 10,
            presentation_sha256: file.sha256,
            authority_epoch: 5,
        }));
        show.native_action_inflight.push_back(AgentNativeActionFlight {
            request_id: 1,
            operation_id: 42,
            show_id: 10,
            deadline: Instant::now() + Duration::from_secs(1),
            trigger: None,
        });
        show.update_click(10, 1, Some(1), Some(3));
        assert!(
            show.chairman_navigation().is_none(),
            "Protocol 4 observation в NativeAction window не доказывает отдельный пользовательский Next"
        );
        show.native_action_inflight.clear();
        show.update_click(10, 1, Some(1), Some(3));
        assert!(
            show.chairman_navigation().is_none(),
            "baseline обновлён; задержанный feedback не становится новым intent"
        );
        show.update_click(10, 1, Some(2), Some(3));
        let event = show.chairman_navigation().expect("следующее независимое изменение");
        assert_eq!(event.click_index, Some(2));
        assert_eq!(event.sequence, 1);
    }


    fn explicit_chairman_show() -> AgentShow {
        let mut show = empty_show();
        let file = file("explicit-chairman.pptx", 'e');
        show.status = PresentationStatus {
            session_id: 7,
            show_id: 10,
            phase: PresentationPhase::Shown,
            file: Some(file.clone()),
            current_slide: Some(1),
            total_slides: Some(5),
            click_index: Some(0),
            click_count: Some(0),
            display_mode: DisplayMode::Native,
            ..PresentationStatus::idle()
        };
        show.current = Some(AgentPresentation::new(
            1,
            10,
            1,
            MaterialKind::PowerPoint,
            file.clone(),
            false,
        ));
        show.last_command_session = 7;
        show.chairman_authority = Some(ChairmanAuthorityState {
            show_id: 10,
            presentation_sha256: file.sha256,
            authority_epoch: 3,
        });
        show.chairman_input_mode = ChairmanInputMode::Explicit;
        show.explicit_capture_latched = true;
        show
    }

    #[test]
    fn explicit_input_queues_distinct_intents_without_native_execution_or_late_ack_replay() {
        let mut show = explicit_chairman_show();
        show.queue_chairman_explicit_action(ppt::NavAction::Next);
        show.queue_chairman_explicit_action(ppt::NavAction::Next);
        let first = show.next_interactive_intent().expect("first intent");
        assert_eq!(first.source_sequence, 1);
        show.confirm_interactive_intent_sent(first.intent_id);
        let second = show.next_interactive_intent().expect("second intent");
        assert_eq!(second.source_sequence, 2);
        assert_ne!(first.intent_id, second.intent_id);
        assert!(show.native_action_inflight.is_empty());
        assert!(show.desired_goto.is_none());
        let accepted = InteractiveIntentAck {
            intent_id: first.intent_id,
            source_sequence: first.source_sequence,
            show_id: first.show_id,
            authority_epoch: first.authority_epoch,
            controller_sequence: 4,
            target_revision: 9,
            operation_id: Some(100),
            outcome: InteractiveIntentOutcome::Accepted,
            reason: None,
        };
        show.apply_interactive_ack(accepted);
        assert_eq!(show.interactive_pending.len(), 1);
        show.apply_interactive_ack(InteractiveIntentAck {
            intent_id: first.intent_id,
            source_sequence: first.source_sequence,
            show_id: first.show_id,
            authority_epoch: first.authority_epoch,
            controller_sequence: 4,
            target_revision: 9,
            operation_id: Some(100),
            outcome: InteractiveIntentOutcome::Duplicate,
            reason: None,
        });
        assert_eq!(show.interactive_pending.len(), 1);
        assert_eq!(show.next_interactive_intent().unwrap().source_sequence, 2);
        assert!(show.native_action_inflight.is_empty());
    }

    #[test]
    fn explicit_input_queue_and_ack_timeout_are_bounded_and_disconnect_does_not_replay() {
        let mut show = explicit_chairman_show();
        for _ in 0..MAX_EXPLICIT_INTENTS {
            show.queue_chairman_explicit_action(ppt::NavAction::Next);
        }
        assert_eq!(show.interactive_pending.len(), MAX_EXPLICIT_INTENTS);
        show.queue_chairman_explicit_action(ppt::NavAction::Next);
        assert_eq!(show.interactive_pending.len(), MAX_EXPLICIT_INTENTS);
        show.interactive_pending[0].queued_at = Instant::now() - EXPLICIT_INTENT_ACK_TIMEOUT;
        show.expire_interactive_intents(Instant::now());
        assert_eq!(show.interactive_pending.len(), MAX_EXPLICIT_INTENTS - 1);
        assert_eq!(
            show.interactive_last_ack.as_ref().unwrap().outcome,
            InteractiveIntentOutcome::Unconfirmed
        );
        show.clear_chairman_authority();
        assert!(show.interactive_pending.is_empty());
        assert!(show.next_interactive_intent().is_none());
        assert!(!show.explicit_capture_latched, "offline не сохраняет перехват клавиш");
        show.queue_chairman_explicit_action(ppt::NavAction::Next);
        assert!(show.interactive_pending.is_empty());
        assert!(show.native_action_inflight.is_empty());
    }


#[test]
fn native_media_resolution_binds_analysis_to_current_material() {
    let identity = presentator_core::interactive::MediaIdentity {
        presentation_sha256: "a".repeat(64),
        slide_id: 256,
        slide_number: 1,
        shape_id: 6,
        relationship_id: "rId3".into(),
        action_id: Some(2),
    };
    let media = presentator_core::interactive::EmbeddedMedia {
        id: presentator_core::interactive::MediaIdentity {
            presentation_sha256: String::new(),
            ..identity.clone()
        },
        kind: presentator_core::interactive::EmbeddedMediaKind::Video,
        start_mode: presentator_core::interactive::EmbeddedMediaStartMode::Auto,
        source_shape_index: 3,
        target: "ppt/media/media1.mp4".into(),
        media_relationship_id: Some("rId2".into()),
        volume: Some(80000),
    };
    let analysis = crate::materials::pptx_analysis::PptxAnalysis {
        embedded_media: vec![media],
        ..Default::default()
    };
    assert!(super::super::resolve_native_media(&analysis, &identity.presentation_sha256, &identity).is_some());
    let wrong_relationship = presentator_core::interactive::MediaIdentity {
        relationship_id: "rId2".into(),
        ..identity.clone()
    };
    assert!(super::super::resolve_native_media(&analysis, &identity.presentation_sha256, &wrong_relationship).is_none());
}
