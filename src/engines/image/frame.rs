use crate::*;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub(crate) struct AgentFrame {
    pub size: [usize; 2],
    pub rgba: Arc<Vec<u8>>,
}

impl AgentFrame {
    pub(crate) fn from_color(image: egui::ColorImage) -> Self {
        Self {
            size: image.size,
            rgba: Arc::new(
                image
                    .pixels
                    .iter()
                    .flat_map(|color| color.to_array())
                    .collect(),
            ),
        }
    }

    pub(crate) fn from_rgba(size: [usize; 2], rgba: Vec<u8>) -> Self {
        Self {
            size,
            rgba: Arc::new(rgba),
        }
    }

    pub(crate) fn identity(&self) -> usize {
        Arc::as_ptr(&self.rgba) as usize
    }
}

/// Кадры фона остаются в обычной памяти до передачи нативной поверхности.
/// Этот тип не владеет egui Context или GPU TextureHandle.
pub(crate) struct AgentBackground {
    frames: Vec<(AgentFrame, Duration)>,
    total: Duration,
    start: Instant,
    shown: usize,
}

impl AgentBackground {
    pub(crate) fn new(frames: background::Frames) -> Self {
        let total = frames.iter().map(|frame| frame.1).sum();
        let frames = frames
            .into_iter()
            .map(|(image, delay)| (AgentFrame::from_color((*image).clone()), delay))
            .collect();
        Self {
            frames,
            total,
            start: Instant::now(),
            shown: 0,
        }
    }

    pub(crate) fn frame(&self) -> &AgentFrame {
        &self.frames[self.shown].0
    }

    pub(crate) fn tick(&mut self) -> Option<Duration> {
        if self.frames.len() < 2 || self.total.is_zero() {
            return None;
        }
        let total = self.total.as_micros().max(1);
        let mut elapsed = Duration::from_micros((self.start.elapsed().as_micros() % total) as u64);
        let mut index = 0;
        while elapsed >= self.frames[index].1 && index + 1 < self.frames.len() {
            elapsed -= self.frames[index].1;
            index += 1;
        }
        self.shown = index;
        Some(self.frames[index].1.saturating_sub(elapsed))
    }
}
