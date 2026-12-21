use crate::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub(crate) struct AgentFrame {
    id: usize,
    pub size: [usize; 2],
    pub rgba: Arc<Vec<u8>>,
}

impl AgentFrame {
    fn new(size: [usize; 2], rgba: Vec<u8>) -> Self {
        static NEXT_ID: AtomicUsize = AtomicUsize::new(1);
        Self {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            size,
            rgba: Arc::new(rgba),
        }
    }

    pub(crate) fn from_color(image: egui::ColorImage) -> Self {
        Self::new(
            image.size,
            image
                .pixels
                .iter()
                .flat_map(|color| color.to_srgba_unmultiplied())
                .collect(),
        )
    }

    pub(crate) fn from_rgba(size: [usize; 2], rgba: Vec<u8>) -> Self {
        Self::new(size, rgba)
    }

    pub(crate) fn identity(&self) -> usize {
        self.id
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

#[cfg(test)]
mod frame_tests {
    use super::AgentFrame;

    #[test]
    fn identity_is_unique_even_after_previous_frame_is_dropped() {
        let first = AgentFrame::from_rgba([1, 1], vec![0, 0, 0, 255]);
        let first_id = first.identity();
        assert_eq!(first.clone().identity(), first_id);
        drop(first);
        let second = AgentFrame::from_rgba([1, 1], vec![0, 0, 0, 255]);
        assert_ne!(second.identity(), first_id);
    }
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
