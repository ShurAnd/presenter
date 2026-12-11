#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PptAnimationMetadata {
    pub slide: u32,
    pub main_sequence_count: Option<u32>,
    pub interactive_sequence_count: Option<u32>,
    pub on_page_click: Option<u32>,
    pub with_previous: Option<u32>,
    pub after_previous: Option<u32>,
    pub shape_click: Option<u32>,
    pub duration_ms: Option<u64>,
    pub effects_read: u32,
    pub effects_total: u32,
    pub effects_unread: u32,
    pub classification_complete: bool,
}

impl PptAnimationMetadata {
    pub fn estimated_navigation_steps(&self) -> Option<u32> {
        if self.classification_complete {
            self.on_page_click
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NextStepDecision {
    Execute,
    Hold,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavAction {
    Next,
    Previous,
}

pub fn next_step_decision(
    last_slide: bool,
    click_index: Option<i32>,
    click_count: Option<i32>,
    expected_steps: u32,
) -> NextStepDecision {
    if !last_slide {
        return NextStepDecision::Execute;
    }
    if let (Some(index), Some(count)) = (click_index, click_count) {
        if index < count {
            return NextStepDecision::Execute;
        }
    }
    let transient_zero = matches!(
        (click_index, click_count),
        (Some(0), Some(0)) | (None, Some(0)) | (Some(0), None) | (None, None)
    );
    if expected_steps > 0 && transient_zero {
        NextStepDecision::Execute
    } else {
        NextStepDecision::Hold
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepPlan {
    Noop,
    Next(u32),
    Previous(u32),
    GotoSlide { slide: usize },
    GotoSlideClick { slide: usize, click: i32 },
    GotoClick(i32),
    Invalid,
}

pub fn step_plan(
    current_slide: usize,
    current_click: Option<i32>,
    current_count: Option<i32>,
    target_slide: usize,
    target_click: i32,
) -> StepPlan {
    if target_slide != current_slide {
        if target_click < 0 {
            return StepPlan::GotoSlideClick {
                slide: target_slide,
                click: target_click,
            };
        }
        if target_click == 0 {
            return StepPlan::GotoSlide { slide: target_slide };
        }
        return StepPlan::GotoSlideClick {
            slide: target_slide,
            click: target_click,
        };
    }
    if target_click < 0 {
        return StepPlan::GotoClick(target_click);
    }
    if target_click == 0 {
        return match current_click {
            Some(0) => StepPlan::Noop,
            _ => StepPlan::GotoClick(0),
        };
    }
    let Some(current) = current_click else {
        return StepPlan::GotoClick(target_click);
    };
    if current == target_click {
        return StepPlan::Noop;
    }
    if current_count.is_some_and(|count| count >= 0 && target_click > count) {
        return StepPlan::Invalid;
    }
    if target_click > current {
        StepPlan::Next(1)
    } else {
        StepPlan::Previous(1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SequentialGuard {
    Proceed,
    Reached,
}

pub fn sequential_step_guard(
    target_slide: usize,
    target_click: i32,
    actual_slide: usize,
    click: Option<i32>,
    count: Option<i32>,
    forward: bool,
) -> Result<SequentialGuard, &'static str> {
    if actual_slide != target_slide {
        return Err("PowerPoint неожиданно сменил слайд");
    }
    let Some(click) = click.filter(|click| *click >= 0) else {
        return Err("ClickIndex неизвестен; последовательная навигация запрещена");
    };
    if click == target_click {
        return Ok(SequentialGuard::Reached);
    }
    if forward {
        if click > target_click {
            return Err("фактический шаг ушёл дальше целевого");
        }
        let Some(count) = count else {
            return Err("ClickCount неизвестен; последовательный Next запрещён");
        };
        if click >= count {
            return Err("достигнут последний шаг слайда; следующий Next запрещён");
        }
    } else {
        if click < target_click {
            return Err("фактический шаг ушёл раньше целевого");
        }
        if click <= 0 {
            return Err("достигнут первый шаг слайда; Previous запрещён");
        }
    }
    Ok(SequentialGuard::Proceed)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClickRange {
    Ok,
    Unknown,
    OutOfRange,
}

pub fn absolute_click_range(click: i32, count: Option<i32>) -> ClickRange {
    if click < 0 {
        return ClickRange::Ok;
    }
    match count {
        None => ClickRange::Unknown,
        Some(count) if click > count => ClickRange::OutOfRange,
        Some(_) => ClickRange::Ok,
    }
}
