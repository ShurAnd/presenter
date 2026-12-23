use super::*;

fn render_target_size(rect: Option<(i32, i32, i32, i32)>) -> Option<(u32, u32)> {
    rect.and_then(|(x, y, width, height)| {
        presentator_visual_lab::Rect::new(x, y, width, height).ok()?.size()
    })
}

fn stage_top_allowed(lab_active: bool, native_shown: bool, pse_active: bool) -> bool {
    !lab_active || (!native_shown && !pse_active)
}

impl AgentShow {
    pub(super) fn stage_target_rect(&self) -> Option<(i32, i32, i32, i32)> {
        self.stage.evidence().monitor_rect
    }

    /// HWND текущего либо ещё освобождающегося видео этого AgentShow. Проверка
    /// процесса/класса не даёт устаревшему значению удерживать сцену.
    fn live_video_hwnd(&self) -> Option<isize> {
        video::first_valid_window(
            self.current
                .iter()
                .chain(self.finishing.iter())
                .filter(|presentation| presentation.kind == MaterialKind::Video)
                .map(|presentation| presentation.hwnd),
            video::own_window_valid
        )
    }

    pub(super) fn video_surface_visible(&self) -> bool {
        self.live_video_hwnd().is_some_and(|hwnd| {
            presentator_visual_lab::window::inspect_window("video", hwnd).is_some_and(|actual| {
                actual.owner_pid == std::process::id()
                    && actual.class == "PresentatorVideo"
                    && actual.visible
                    && !actual.minimized
                    && actual.rect.size().is_some()
                    && presentator_visual_lab::window::coverage("agent", "video", hwnd, actual.rect)
                        .fully_visible
            })
        })
    }

    /// Удержать показ поверх обычных окон и убрать с экрана основное окно
    /// Agent. Проверки редкие (500 мс): при нормальном порядке ничего не
    /// отправляется, при нарушении — один SetWindowPos/ Minimize.
    pub(super) fn hold_show_windows(&mut self) {
        let now = Instant::now();
        if now < self.window_guard_at {
            return;
        }
        self.window_guard_at = now + Duration::from_millis(500);
        let Some(current) = self.current.as_ref() else {
            // Сцена без материала (фон/таймер/часы) также занимает экран.
            if self.stage_visible {
                if !self.main_minimized || !ppt::main_window_minimized(self.main_hwnd) {
                    native_stage::minimize_main(self.main_hwnd);
                    self.main_minimized = true;
                }
                return;
            }
            // Основное окно возвращаем только после фактического завершения
            // показа и всех ожидающих/закрывающихся runtime, а не по одному
            // признаку stage_visible.
            if self.main_minimized
                && self.finishing.is_none()
                && self.queued_open.is_none()
                && !self.stage_visible
            {
                native_stage::restore_main(self.main_hwnd);
                self.main_minimized = false;
            }
            return;
        };
        if current.closing || current.display_mode == DisplayMode::Pse {
            return;
        }
        // Основное окно Agent не должно перекрывать показ. Минимизация уже
        // используется существующим PPT-launch и не останавливает event loop.
        if !self.main_minimized || !ppt::main_window_minimized(self.main_hwnd) {
            native_stage::minimize_main(self.main_hwnd);
            self.main_minimized = true;
        }
        // Видеопоток единолично владеет парой video/stage, пока HWND жив.
        // 500-мс guard не должен конкурировать с ним даже при смене материала.
        if self.live_video_hwnd().is_some() {
            return;
        }
        match current.kind {
            MaterialKind::Pdf | MaterialKind::Image if !current.is_raster() => {
                // Сцена уже AlwaysOnTop; повторная дешёвая проверка закрывает
                // случай, когда порядок окон был нарушен извне.
                ppt::stage_topmost(true);
            }
            _ if current.is_raster() => {
                ppt::stage_topmost(true);
            }
            MaterialKind::PowerPoint if current.phase == PptPhase::Shown && current.hwnd != 0 => {
                // Окно проверяется по PID и классу; чужие PowerPoint не трогаем.
                // Невидимое/сменившееся окно не ошибка — повторим на следующем тике.
                if let Some(rect) = self.stage_target_rect() {
                    display::fit_hwnd(current.hwnd, rect, 0);
                }
                let _ = ppt::hold_slideshow_topmost(current.hwnd, self.host.powerpoint_pid());
            }
            _ => {}
        }
    }

    pub(super) fn stage_window(&mut self) {
        if self.current.as_ref().is_some_and(|current| {
            current.display_mode == DisplayMode::Pse
                && current.phase == PptPhase::Shown
                && self.status.phase == PresentationPhase::Shown
        }) {
            return;
        }
        if !self.stage_visible {
            self.stage.hide();
            return;
        }
        let inputs = self.stage.take_inputs();
        let video_chair = self.chairman_video_ready();
        let video_phase = self.status.video.as_ref().map(|video| video.state);
        let pdf_nav_state = self.pdf.as_ref().map(|pdf| (pdf.position.desired(), pdf.position.total()));
        let mut local_pdf_page = None;
        for input in inputs {
            match input {
                native_stage::NativeStageInput::Close => self.close_local(),
                native_stage::NativeStageInput::Escape => self.esc(),
                native_stage::NativeStageInput::DoubleClick if self.background_scene_active() => {
                    self.close_background_scene();
                }
                native_stage::NativeStageInput::DoubleClick => {}
                native_stage::NativeStageInput::Key(key) => {
                    if video_chair {
                        let action = match key {
                            0x20 => video_phase.and_then(video_space_action),
                            0x53 => Some(ChairmanVideoControl::Stop),
                            0x52 => Some(ChairmanVideoControl::Restart),
                            _ => None,
                        };
                        if action.is_some() {
                            self.chairman_video_action = action;
                        }
                    }
                    if let Some((desired, total)) = pdf_nav_state {
                        local_pdf_page = match key {
                            0x27 | 0x22 => total.map_or(Some(desired.saturating_add(1)), |total| {
                                (desired < total).then_some(desired + 1)
                            }),
                            0x25 | 0x21 => (desired > 1).then_some(desired - 1),
                            0x24 => (desired > 1).then_some(1),
                            0x23 => total.filter(|total| desired < *total),
                            _ => None,
                        };
                    }
                }
            }
        }
        let native_shown = self.current.as_ref().is_some_and(|current| {
            current.kind == MaterialKind::PowerPoint
                && current.display_mode == DisplayMode::Native
                && current.phase == PptPhase::Shown
                && !current.closing
        });
        let normal_top = stage_top_allowed(
            presentator_visual_lab::is_active(),
            native_shown,
            self.current.as_ref().is_some_and(|current| current.display_mode == DisplayMode::Pse),
        );
        let video_hwnd = self.live_video_hwnd();
        let video_active = video_hwnd.is_some();
        let top = video::stage_on_top(normal_top, video_hwnd);
        let sent = self.stage_sent;
        let previous_top = self.stage_top;
        if sent && previous_top != Some(top) {
            let gen = self.current.as_ref().map_or(0, |current| current.com_gen);
            jlog!("[AgentShow] STAGE_ZORDER_CHANGED gen={gen} top={top} previous={previous_top:?} video={video_active}");
        }
        let render_size = render_target_size(self.stage_target_rect());
        let pdf_gen = self.current.as_ref().filter(|current| current.kind == MaterialKind::Pdf)
            .map(|current| current.com_gen);
        if let (Some(gen), Some((width, height))) = (pdf_gen, render_size) {
            if let Some(pdf) = self.pdf.as_mut() {
                pdf.want(width, height, gen);
            }
        }
        let pdf_view = pdf_gen.and_then(|gen| self.pdf.as_ref().and_then(|pdf| pdf.frame(gen)));
        let image_gen = self.current.as_ref().filter(|current| current.kind == MaterialKind::Image)
            .map(|current| current.com_gen);
        let image_view = image_gen.and_then(|_| self.image.as_ref().and_then(agent_image::ImageRuntime::frame).cloned());
        let raster_gen = self.current.as_ref().filter(|current| current.is_raster())
            .map(|current| current.com_gen);
        let raster_view = raster_gen.and_then(|_| self.raster.as_ref().and_then(agent_raster::RasterRuntime::frame));
        let material_visible = image_view.is_some() || raster_view.is_some() || pdf_view.is_some();
        let scene = self.scene.clone();
        let scene_extra = self.scene_received.elapsed().as_millis() as u64;
        let overlay = if material_visible {
            None
        } else if let Some(scene) = scene.as_ref().filter(|scene| scene.kind == SceneKind::Timer) {
            scene.timer.as_ref().map(|timer| {
                let info = crate::network::net::TimerInfo {
                    countdown: timer.countdown,
                    total: timer.total,
                    elapsed: timer.elapsed_ms + if timer.running { scene_extra } else { 0 },
                    running: timer.running,
                };
                let (text, phase) = presentator_core::timer_text(&info, 0);
                native_stage::SceneOverlay::Timer { text, phase }
            })
        } else if scene.as_ref().is_some_and(|scene| scene.kind == SceneKind::Clock) {
            let time = screen::local_time();
            Some(native_stage::SceneOverlay::Clock {
                time: format!("{:02}:{:02}", time.h, time.m),
                date: screen::date_text(&time),
            })
        } else {
            None
        };
        let selected = image_view.as_ref().map(|frame| (frame, false)).or_else(|| {
            raster_view.as_ref().map(|(_, frame, _)| (frame, false))
        }).or_else(|| {
            pdf_view.as_ref().map(|(_, frame, _)| (frame, false))
        });
        let focus = top && !presentator_visual_lab::is_active() && (!sent || previous_top != Some(true));
        let presented = self.stage.present(
            selected.map(|(frame, _)| frame.clone()),
            selected.is_some_and(|(_, cover)| cover),
            overlay,
            top,
            focus,
        );
        if let Err(error) = presented {
            if self.current.is_some() {
                self.fail_current(format!("нативная сцена недоступна: {error}"));
            } else {
                self.status.error = Some(format!("нативная сцена недоступна: {error}"));
                self.dirty = true;
            }
            return;
        }
        let painted = presented.map_or(false, |presentation| presentation.painted);
        self.stage_sent = true;
        self.stage_top = Some(top);
        if focus {
            let gen = self.current.as_ref().map_or(0, |current| current.com_gen);
            jlog!("[AgentShow] STAGE_FOCUS_REQUESTED show={gen} previous_top={previous_top:?}");
        }
        if painted {
            if let Some(gen) = image_gen.filter(|_| image_view.is_some()) {
                self.image_presented(gen);
            }
            if let (Some(gen), Some((page, frame, true))) = (pdf_gen, pdf_view) {
                self.pdf_presented(gen, page, frame);
            }
            if let (Some(gen), Some((slide, frame, true))) = (raster_gen, raster_view) {
                self.raster_presented(gen, slide, frame);
            }
        }
        if let Some(page) = local_pdf_page {
            if self.status.phase == PresentationPhase::Shown
                && self.current.as_ref().is_some_and(|current| !current.closing)
            {
                self.reset_goto();
                if let Some(pdf) = self.pdf.as_mut() {
                    if pdf.request(page).is_ok() {
                        self.status.error = None;
                        self.dirty = true;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod geometry_regressions {
    use super::{render_target_size, stage_top_allowed};
    use presentator_visual_lab::{geometry::compute_layout, Rect};

    fn engines() -> Vec<String> {
        ["pse", "native", "raster"].into_iter().map(str::to_string).collect()
    }

    #[test]
    fn g11_primary_xywh_uses_width_and_height() {
        assert_eq!(render_target_size(Some((0, 0, 1920, 1080))), Some((1920, 1080)));
    }

    #[test]
    fn g12_positive_origin_does_not_change_render_size() {
        assert_eq!(render_target_size(Some((1920, 0, 1920, 1080))), Some((1920, 1080)));
    }

    #[test]
    fn g13_negative_x_does_not_change_render_size() {
        assert_eq!(render_target_size(Some((-1920, 0, 1920, 1080))), Some((1920, 1080)));
    }

    #[test]
    fn g14_negative_y_does_not_change_render_size() {
        assert_eq!(render_target_size(Some((0, -1080, 1920, 1080))), Some((1920, 1080)));
    }

    #[test]
    fn g15_agent_one_lab_viewport_is_full_size() {
        assert_eq!(render_target_size(Some((960, 60, 960, 478))), Some((960, 478)));
    }

    #[test]
    fn g16_agent_two_lab_viewport_is_full_size() {
        assert_eq!(render_target_size(Some((0, 562, 960, 478))), Some((960, 478)));
    }

    #[test]
    fn g17_agent_three_lab_viewport_is_full_size() {
        assert_eq!(render_target_size(Some((960, 562, 960, 478))), Some((960, 478)));
    }

    #[test]
    fn g18_odd_dimensions_are_preserved() {
        assert_eq!(render_target_size(Some((-17, 23, 1367, 769))), Some((1367, 769)));
    }

    #[test]
    fn g19_dpi125_scales_chrome_not_physical_render_pixels() {
        let layout = compute_layout("g19", 1, Rect::new(0, 0, 2560, 1440).unwrap(), 120, 3, &engines(), None).unwrap();
        let rect = layout.participants[1].viewport.rect;
        assert_eq!(render_target_size(Some(rect.as_xywh())), Some((1280, 667)));
        assert_eq!(layout.dpi, 120);
    }

    #[test]
    fn g20_dpi150_scales_chrome_not_physical_render_pixels() {
        let layout = compute_layout("g20", 1, Rect::new(0, 0, 1920, 1080).unwrap(), 144, 3, &engines(), None).unwrap();
        let rect = layout.participants[1].viewport.rect;
        assert_eq!(render_target_size(Some(rect.as_xywh())), Some((960, 477)));
        assert_eq!(layout.dpi, 144);
    }

    #[test]
    fn g21_expand_restore_requests_each_actual_size_once_per_change() {
        let grid = compute_layout("g21", 1, Rect::new(0, 0, 1920, 1040).unwrap(), 96, 3, &engines(), None).unwrap();
        let expanded = compute_layout("g21", 2, grid.monitor, 96, 3, &engines(), Some("agent-01")).unwrap();
        let restored = compute_layout("g21", 3, grid.monitor, 96, 3, &engines(), None).unwrap();
        let grid_size = render_target_size(Some(grid.participants[1].viewport.rect.as_xywh()));
        let expanded_size = render_target_size(Some(expanded.participants[1].viewport.rect.as_xywh()));
        assert_eq!(grid_size, Some((960, 478)));
        assert_eq!(expanded_size, Some((1920, 980)));
        assert_eq!(render_target_size(Some(restored.participants[1].viewport.rect.as_xywh())), grid_size);
    }

    #[test]
    fn g22_monitor_change_with_equal_size_keeps_render_resolution() {
        let first = render_target_size(Some((0, 0, 1920, 1080)));
        let second = render_target_size(Some((-1920, 0, 1920, 1080)));
        assert_eq!(first, second);
    }

    #[test]
    fn g23_invalid_geometry_does_not_create_render_request() {
        assert_eq!(render_target_size(None), None);
        assert_eq!(render_target_size(Some((0, 0, 0, 1080))), None);
        assert_eq!(render_target_size(Some((0, 0, 1920, -1))), None);
        assert_eq!(render_target_size(Some((i32::MAX - 5, 0, 10, 10))), None);
    }

    #[test]
    fn render_size_is_origin_invariant_for_equal_dimensions() {
        for rect in [
            (0, 0, 960, 478),
            (960, 60, 960, 478),
            (-960, -478, 960, 478),
            (1920, -1080, 960, 478),
        ] {
            assert_eq!(render_target_size(Some(rect)), Some((960, 478)));
        }
    }

    #[test]
    fn native_shown_does_not_compete_with_stage_topmost() {
        assert!(!stage_top_allowed(true, true, false));
        assert!(stage_top_allowed(true, false, false));
        assert!(!stage_top_allowed(true, false, true));
        assert!(stage_top_allowed(false, true, true));
    }
}
