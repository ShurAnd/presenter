use super::*;

    fn ppt_flow(slide: u32, click: i32, count: Option<i32>) -> OperatorPpt {
        OperatorPpt {
            gen: 1,
            hwnd: 0,
            total: Some(10),
            slide: Some(slide),
            click: Some(click),
            click_count: count,
            ready: true,
            desired: None,
            queued: VecDeque::new(),
            pending_unknown: None,
            unknown_since: None,
            in_flight: None,
            request_seq: 0,
            no_progress: 0,
            retry_at: None,
            animation_slide: Some(slide),
            previous_slide: None,
            correction_started: None,
            last_forward_at: None,
            best_distance: None,
            corrections: 0,
            suppressed: None,
            path: PathBuf::from("C:\\deck.pptx"),
            doc_name: "deck.pptx".into(),
            suppress_until: Instant::now(),
            last_observed: Some((slide, Some(click))),
            observed_since: Instant::now(),
            intent_sent_for: None,
            native_action_inflight: VecDeque::new(),
        }
    }

    fn closing_ppt(gen: u64) -> OperatorClosing {
        OperatorClosing {
            generation: gen,
            group_id: 1,
            material_sha256: "a".repeat(64),
            kind: MaterialKind::PowerPoint,
            started: Instant::now(),
            deadline: Instant::now() + OPERATOR_RELEASE_TIMEOUT,
            done: None,
            wait_ppt: true,
            reason: "test".into(),
            path: Some(PathBuf::from("C:\\deck.pptx")),
            doc_name: "deck.pptx".into(),
            pdf: None,
            video: None,
            confirmed: false,
        }
    }

    fn seed_application_material(app: &mut App, mut item: Item) -> u64 {
        use crate::application::commands::{AppCommand, CommandReply};
        use crate::application::material_runtime::MaterialCommand;
        use crate::application::materials::NewMaterial;

        let src = item.src.clone();
        let sha = crate::fleet::transfer::sha256_file_cancellable(
            &src,
            &std::sync::atomic::AtomicBool::new(false),
        )
        .unwrap();
        let size = std::fs::metadata(&src).unwrap().len();
        let slides_root = src.parent().unwrap_or_else(|| std::path::Path::new(".")).to_path_buf();
        let added = app.application.submit(AppCommand::Material(MaterialCommand::AddMaterials {
            materials: vec![NewMaterial { path: src.clone(), name: Some(item.name.clone()) }],
            slides_root,
        }));
        assert!(matches!(added, CommandReply::Accepted { .. }), "AddMaterials: {added:?}");
        let snapshot = app.application.snapshot();
        let material = snapshot
            .materials
            .materials
            .iter()
            .find(|material| material.src == src)
            .expect("материал добавлен в Application Runtime");
        let id = material.id;
        let generation = material.hash_generation;
        for command in [
            MaterialCommand::PreparationFinished {
                id,
                generation,
                result: Ok((item.pdf.clone(), item.pages)),
                linked: item.linked.clone(),
            },
            MaterialCommand::IdentityReady { id, generation, sha256: sha.clone(), size },
        ] {
            let result = app.application.submit(AppCommand::Material(command));
            assert!(matches!(result, CommandReply::Accepted { .. }), "material preparation: {result:?}");
        }
        item.id = id;
        app.session.next_id = app.session.next_id.max(id.saturating_add(1));
        app.material_identity.seed(id, &src, &sha, size);
        app.session.items.push(item);
        app.application_pump();
        id
    }

    fn image_item(app: &mut App, _id: u64) -> u64 {
        let src = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/3.0/image_1920x1080.png");
        seed_application_material(app, Item {
            id: 0,
            name: "standalone.png".into(),
            kind: KIND_IMAGE.into(),
            src,
            pdf: None,
            pages: 1,
            status: Status::Ready,
            slides: None,
            repeat: false,
            linked: Vec::new(),
        })
    }

    fn set_animation_steps(app: &mut App, slide: u32, steps: u32, total: u32) {
        let mut analysis = crate::materials::pptx_analysis::PptxAnalysis {
            slide_count: total as usize,
            ..Default::default()
        };
        analysis.slide_animations.insert(
            slide,
            crate::materials::pptx_analysis::SlideAnimationInfo {
                slide,
                estimated_steps: Some(steps),
                confidence: crate::materials::pptx_analysis::AnimationConfidence::Estimated,
                ..Default::default()
            },
        );
        app.pptx_analysis.set_ready(
            1,
            PathBuf::from("C:\\standalone.pptx"),
            &"a".repeat(64),
            analysis,
        );
        app.refresh_animation_metadata_for_test(slide);
    }

    fn complete_com(slide: u32, steps: u32) -> ppt::PptAnimationMetadata {
        ppt::PptAnimationMetadata {
            slide,
            main_sequence_count: Some(steps),
            on_page_click: Some(steps),
            effects_read: steps,
            effects_total: steps,
            classification_complete: true,
            ..Default::default()
        }
    }

    fn partial_com(slide: u32, total: u32, read: u32) -> ppt::PptAnimationMetadata {
        ppt::PptAnimationMetadata {
            slide,
            main_sequence_count: Some(total),
            effects_read: read,
            effects_total: total,
            effects_unread: total.saturating_sub(read),
            classification_complete: false,
            ..Default::default()
        }
    }

    fn inject_com(
        app: &mut App,
        request_id: u64,
        slide: u32,
        result: Result<ppt::PptAnimationMetadata, String>,
    ) -> bool {
        app.operator_runtime.animation_com_inflight = Some((request_id, slide));
        app.operator_runtime_on_animation_metadata(40, request_id, slide, result)
    }

    fn standalone_ppt_app(slide: u32, click: i32, count: Option<i32>, total: u32) -> App {
        let mut app = crate::test_support::test_app();
        app.cfg.operator_show_material = true;
        app.operator_runtime.standalone = true;
        app.operator_runtime.material = Some(OperatorMaterial {
            group_id: 0,
            standalone: true,
            kind: MaterialKind::PowerPoint,
            file: FileMeta {
                sha256: "a".repeat(64),
                size: 1,
                name: "standalone.pptx".into(),
            },
            path: PathBuf::from("C:\\standalone.pptx"),
            total_hint: Some(total),
        });
        app.operator_runtime.ppt = Some(ppt_flow(slide, click, count));
        app.operator_runtime.ppt.as_mut().unwrap().gen = 40;
        app.operator_runtime.ppt.as_mut().unwrap().total = Some(total);
        app.operator_runtime.ppt.as_mut().unwrap().hwnd = 0x1234;
        app.operator_runtime.state = OperatorRuntimeState::Visible;
        app.operator_runtime.local_total = Some(total);
        app
    }

    fn pump_call(ppt: &mut OperatorPpt, now: Instant) -> Option<(u32, Option<i32>)> {
        let mut call = None;
        let outcome = operator_ppt_pump_with(
            ppt,
            |target, _| {
                call = Some((target.slide, target.click));
                Ok(())
            },
            now,
        );
        assert!(!outcome.suppressed, "тестовый backend не отказывает");
        call
    }

    /// Завершить текущий вызов тестового backend и переместить фактическую
    /// позицию в его цель, как это сделал бы PowerPoint.
    fn finish_pump_call(
        ppt: &mut OperatorPpt,
        now: Instant,
        click_count: Option<i32>,
    ) -> Option<(u32, Option<i32>)> {
        let flight = ppt.in_flight.as_ref().copied()?;
        ppt.slide = Some(flight.target.slide);
        ppt.animation_slide = ppt.slide;
        ppt.click = match flight.target.click {
            Some(-2) => click_count.or(Some(0)),
            Some(click) if click >= 0 => Some(click),
            _ => Some(0),
        };
        ppt.click_count = click_count;
        ppt.previous_slide = None;
        let outcome = operator_ppt_completed(ppt, flight.request_id, &Ok(()), now);
        assert!(!outcome.suppressed, "тестовый переход достигает цели");
        Some((flight.target.slide, flight.target.click))
    }

    fn drain_backend_calls(app: &mut App, now: Instant) -> Vec<(u32, Option<i32>)> {
        let mut calls = Vec::new();
        loop {
            app.operator_runtime_process_standalone_pending(now);
            let slide = app
                .operator_runtime
                .ppt
                .as_ref()
                .and_then(|ppt| ppt.slide);
            let Some(call) = app
                .operator_runtime
                .ppt
                .as_mut()
                .and_then(|ppt| pump_call(ppt, now))
            else {
                break;
            };
            calls.push(call);
            // При входе на следующий слайд ClickCount относится уже к нему.
            // Для проверки перехода через несколько слайдов задаём 0 анимаций.
            let count = if call.0 != slide.unwrap_or(call.0) {
                Some(0)
            } else {
                app.operator_runtime
                    .ppt
                    .as_ref()
                    .and_then(|ppt| ppt.click_count)
            };
            finish_pump_call(app.operator_runtime.ppt.as_mut().unwrap(), now, count);
        }
        calls
    }

    mod documents;
    mod legacy_powerpoint;
    mod lifecycle;
    mod animations;
