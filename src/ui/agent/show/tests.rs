use super::*;

    fn file(name: &str, sha: char) -> FileMeta {
        FileMeta { sha256: sha.to_string().repeat(64), size: 42, name: name.into() }
    }

    fn current(operation_id: u64, show_id: u64, file: FileMeta) -> AgentPresentation {
        let kind = MaterialKind::from_name(&file.name).unwrap();
        AgentPresentation::new(operation_id, show_id, show_id, kind, file, false)
    }

    fn empty_show() -> AgentShow {
        AgentShow::new(0, None)
    }

    fn dummy_resolve() -> Receiver<Result<PathBuf, String>> {
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = tx.send(Ok(PathBuf::from("C:\\agent-cache\\deck.pptx")));
        rx
    }

    fn test_open(show: &mut AgentShow, operation_id: u64, show_id: u64, file: FileMeta) {
        let kind = MaterialKind::from_name(&file.name).unwrap();
        show.begin_open(operation_id, show_id, kind, file, dummy_resolve(), false);
    }

    fn test_queue(show: &mut AgentShow, operation_id: u64, show_id: u64, file: FileMeta) {
        let kind = MaterialKind::from_name(&file.name).unwrap();
        show.queue_open(operation_id, show_id, kind, file, dummy_resolve(), false);
    }

    /// Детерминированный тестовый COM backend: фиксирует фактические вызовы
    /// `step_plan`, а не только конечную позицию. Он не является физическим
    /// воспроизведением анимации PowerPoint.
    struct RecordingStepBackend {
        slide: usize,
        click: Option<i32>,
        count: Option<i32>,
        calls: Vec<ppt::StepPlan>,
        request_ids: Vec<u64>,
    }

    impl RecordingStepBackend {
        fn new(slide: usize, click: i32, count: i32) -> Self {
            Self {
                slide,
                click: Some(click),
                count: Some(count),
                calls: Vec::new(),
                request_ids: Vec::new(),
            }
        }

        fn apply(&mut self, request: GotoRequest) -> Result<(), String> {
            if request.slide as usize != self.slide {
                // Новый слайд: у него собственный подтверждённый ClickCount.
                self.count = Some(2);
            }
            let plan = ppt::step_plan(
                self.slide,
                self.click,
                self.count,
                request.slide as usize,
                request.click.unwrap_or(0)
            );
            self.calls.push(plan);
            match plan {
                ppt::StepPlan::Noop => {}
                ppt::StepPlan::Next(steps) => {
                    self.click = self.click.map(|click| click + steps as i32);
                }
                ppt::StepPlan::Previous(steps) => {
                    self.click = self.click.map(|click| click - steps as i32);
                }
                ppt::StepPlan::GotoSlide { slide } => {
                    self.slide = slide;
                    self.click = Some(0);
                    self.count = Some(2);
                }
                ppt::StepPlan::GotoSlideClick { slide, click } => {
                    self.slide = slide;
                    self.click = Some(click);
                    self.count = Some(2);
                }
                ppt::StepPlan::GotoClick(click) => {
                    self.click = Some(click);
                }
                ppt::StepPlan::Invalid => {
                    return Err("тестовый backend отклонил шаг".into());
                }
            }
            Ok(())
        }
    }

    fn five_rapid_next_commands() -> Vec<crate::application::show_coordinator::SlideCommand> {
        use crate::application::show_coordinator::{ParticipantSeed, ShowCoordinator};
        let material = file("a.pptx", 'a');
        let mut coordinator = ShowCoordinator::default();
        coordinator.start(
            1,
            material.clone(),
            vec![ParticipantSeed {
                agent_id: "a".into(),
                session_id: 1,
                show_id: 10,
                slide_sync: true,
                chairman_control: false,
                raster_show: true,
                chairman_ack: false,
            }]
        );
        coordinator.update_slide_animation_capability("a", true);
        coordinator.update_absolute_click_capability("a", false);
        let mut status = PresentationStatus::idle();
        status.session_id = 1;
        status.operation_id = 100;
        status.show_id = 10;
        status.phase = PresentationPhase::Shown;
        status.file = Some(material);
        status.current_slide = Some(5);
        status.total_slides = Some(10);
        status.click_index = Some(0);
        status.click_count = Some(4);
        status.state_seq = 1;
        coordinator.on_status("a", &status, Instant::now());
        let mut operation = 1000;
        let mut commands = Vec::new();
        for _ in 0..5 {
            let plan = coordinator
                .next(Instant::now(), &mut || {
                    operation += 1;
                    operation
                })
                .expect("Next должен быть допустим");
            commands.extend(plan.commands);
        }
        commands
    }

    mod formats;
    mod lifecycle;
    mod navigation;
    mod recovery;
    mod video_runtime;
