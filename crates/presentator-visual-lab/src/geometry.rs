use serde::{Deserialize, Serialize};

pub const LAYOUT_SCHEMA: u32 = 1;
pub const MAX_AGENTS: usize = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    pub fn new(x: i32, y: i32, width: i32, height: i32) -> Result<Self, String> {
        let rect = Self { x, y, width, height };
        rect.validate()?;
        Ok(rect)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.width <= 0 || self.height <= 0 {
            return Err(format!("ширина и высота должны быть положительными: {self:?}"));
        }
        if self.width > 32_768 || self.height > 32_768 {
            return Err(format!("область превышает 32768 пикселей: {self:?}"));
        }
        let right = self.right_i64();
        let bottom = self.bottom_i64();
        if right > i32::MAX as i64 || bottom > i32::MAX as i64 {
            return Err(format!("координаты области переполняют i32: {self:?}"));
        }
        Ok(())
    }

    pub fn right_i64(self) -> i64 {
        self.x as i64 + self.width as i64
    }

    pub fn bottom_i64(self) -> i64 {
        self.y as i64 + self.height as i64
    }

    pub fn right(self) -> i32 {
        self.right_i64() as i32
    }

    pub fn bottom(self) -> i32 {
        self.bottom_i64() as i32
    }

    pub fn as_xywh(self) -> (i32, i32, i32, i32) {
        (self.x, self.y, self.width, self.height)
    }

    pub fn as_ltrb(self) -> (i32, i32, i32, i32) {
        (self.x, self.y, self.right(), self.bottom())
    }

    pub fn size(self) -> Option<(u32, u32)> {
        self.validate().ok().map(|_| (self.width as u32, self.height as u32))
    }

    pub fn content_rect(self, source_width: u32, source_height: u32, cover: bool) -> Option<Self> {
        self.validate().ok()?;
        if source_width == 0 || source_height == 0 {
            return None;
        }
        if cover {
            return Some(self);
        }
        let scale = (self.width as f64 / source_width as f64)
            .min(self.height as f64 / source_height as f64);
        let width = ((source_width as f64 * scale).round() as i32).max(1);
        let height = ((source_height as f64 * scale).round() as i32).max(1);
        Self::new(
            self.x + (self.width - width) / 2,
            self.y + (self.height - height) / 2,
            width,
            height,
        ).ok()
    }

    pub fn intersection(self, other: Self) -> Option<Self> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let right = self.right().min(other.right());
        let bottom = self.bottom().min(other.bottom());
        (right > x && bottom > y).then(|| Self {
            x,
            y,
            width: right - x,
            height: bottom - y,
        })
    }

    fn inset_top(self, amount: i32) -> Result<Self, String> {
        Self::new(self.x, self.y + amount, self.width, self.height - amount)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LabViewport {
    pub rect: Rect,
    pub tile_rect: Rect,
    pub dpi: u32,
    pub session_id: String,
    pub participant_id: String,
    pub generation: u64,
    pub visible: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DisplayTarget {
    Monitor { device: String, rect: Rect },
    LabViewport(LabViewport),
}

impl DisplayTarget {
    pub fn rect(&self) -> Rect {
        match self {
            Self::Monitor { rect, .. } => *rect,
            Self::LabViewport(viewport) => viewport.rect,
        }
    }

    pub fn is_lab(&self) -> bool {
        matches!(self, Self::LabViewport(_))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParticipantLayout {
    pub participant_id: String,
    pub engine: Option<String>,
    pub viewport: LabViewport,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LabLayout {
    pub schema: u32,
    pub session_id: String,
    pub generation: u64,
    pub monitor: Rect,
    pub dpi: u32,
    pub control_height: i32,
    pub tile_header_height: i32,
    pub expanded: Option<String>,
    pub compact_warning: Option<String>,
    pub participants: Vec<ParticipantLayout>,
}

impl LabLayout {
    pub fn participant(&self, participant_id: &str) -> Option<ParticipantLayout> {
        self.participants
            .iter()
            .find(|participant| participant.participant_id == participant_id)
            .cloned()
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.schema != LAYOUT_SCHEMA {
            return Err(format!("неподдерживаемый schema Visual Lab: {}", self.schema));
        }
        validate_session_id(&self.session_id)?;
        if self.generation == 0 {
            return Err("generation Visual Lab должна начинаться с 1".into());
        }
        self.monitor.validate()?;
        if !(96..=768).contains(&self.dpi) {
            return Err(format!("некорректный DPI Visual Lab: {}", self.dpi));
        }
        if self.control_height < 0 || self.tile_header_height < 0 {
            return Err("отрицательная высота панели Visual Lab".into());
        }
        if self.participants.is_empty() || self.participants.len() > MAX_AGENTS + 1 {
            return Err("Visual Lab поддерживает Operator и 1–3 Agent".into());
        }
        if self.participants.first().map(|p| p.participant_id.as_str()) != Some("controller") {
            return Err("первая область Visual Lab должна принадлежать Operator".into());
        }
        let mut visible_rects = Vec::new();
        for (index, participant) in self.participants.iter().enumerate() {
            validate_participant_id(&participant.participant_id, index)?;
            let viewport = &participant.viewport;
            if viewport.session_id != self.session_id
                || viewport.participant_id != participant.participant_id
                || viewport.generation != self.generation
                || viewport.dpi != self.dpi
            {
                return Err(format!("identity viewport {} не совпадает с session", participant.participant_id));
            }
            viewport.rect.validate()?;
            viewport.tile_rect.validate()?;
            if viewport.rect.intersection(self.monitor) != Some(viewport.rect)
                || viewport.tile_rect.intersection(self.monitor) != Some(viewport.tile_rect)
            {
                return Err(format!("viewport {} выходит за монитор", participant.participant_id));
            }
            if viewport.visible {
                if visible_rects.iter().any(|other: &Rect| other.intersection(viewport.rect).is_some()) {
                    return Err(format!("viewport {} пересекается с соседней областью", participant.participant_id));
                }
                visible_rects.push(viewport.rect);
            }
        }
        if let Some(expanded) = &self.expanded {
            if !self.participants.iter().any(|participant| &participant.participant_id == expanded) {
                return Err("развёрнутый участник отсутствует в layout".into());
            }
            if self.participants.iter().filter(|participant| participant.viewport.visible).count() != 1 {
                return Err("при разворачивании видимой должна быть ровно одна область".into());
            }
        }
        Ok(())
    }
}

pub fn participant_ids(agents: usize) -> Result<Vec<String>, String> {
    if !(1..=MAX_AGENTS).contains(&agents) {
        return Err("количество Agent должно быть от 1 до 3".into());
    }
    Ok(std::iter::once("controller".to_string())
        .chain((1..=agents).map(|index| format!("agent-{index:02}")))
        .collect())
}

pub fn compute_layout(
    session_id: &str,
    generation: u64,
    monitor: Rect,
    dpi: u32,
    agents: usize,
    engines: &[String],
    expanded: Option<&str>,
) -> Result<LabLayout, String> {
    validate_session_id(session_id)?;
    monitor.validate()?;
    if generation == 0 {
        return Err("generation Visual Lab должна начинаться с 1".into());
    }
    if !(96..=768).contains(&dpi) {
        return Err(format!("некорректный DPI Visual Lab: {dpi}"));
    }
    let participants = participant_ids(agents)?;
    if engines.len() != agents {
        return Err("список движков должен содержать ровно одно значение на Agent".into());
    }
    if let Some(selected) = expanded {
        if !participants.iter().any(|participant| participant == selected) {
            return Err(format!("неизвестная область для разворачивания: {selected}"));
        }
    }
    let scale = dpi as f64 / 96.0;
    let control_height = (36.0 * scale).round() as i32;
    let tile_header_height = (24.0 * scale).round() as i32;
    let content = Rect::new(monitor.x, monitor.y + control_height, monitor.width, monitor.height - control_height)?;
    let left_width = content.width / 2;
    let right_width = content.width - left_width;
    let top_height = content.height / 2;
    let bottom_height = content.height - top_height;
    let grid = [
        Rect::new(content.x, content.y, left_width, top_height)?,
        Rect::new(content.x + left_width, content.y, right_width, top_height)?,
        Rect::new(content.x, content.y + top_height, left_width, bottom_height)?,
        Rect::new(content.x + left_width, content.y + top_height, right_width, bottom_height)?,
    ];
    let expanded_tile = expanded.and_then(|selected| participants.iter().position(|id| id == selected));
    let compact_warning = grid.iter().any(|tile| tile.width < 640 || tile.height - tile_header_height < 360)
        .then(|| "Области малы для полного интерфейса: используйте масштаб Operator или разворачивание.".to_string());
    let mut layout = LabLayout {
        schema: LAYOUT_SCHEMA,
        session_id: session_id.into(),
        generation,
        monitor,
        dpi,
        control_height,
        tile_header_height,
        expanded: expanded.map(str::to_string),
        compact_warning,
        participants: Vec::new(),
    };
    for (index, participant_id) in participants.into_iter().enumerate() {
        let tile_rect = if expanded == Some(participant_id.as_str()) { content } else { grid[index] };
        let viewport_rect = tile_rect.inset_top(tile_header_height)?;
        layout.participants.push(ParticipantLayout {
            viewport: LabViewport {
                rect: viewport_rect,
                tile_rect,
                dpi,
                session_id: session_id.into(),
                participant_id: participant_id.clone(),
                generation,
                visible: expanded_tile.is_none_or(|selected| selected == index),
            },
            participant_id,
            engine: (index > 0).then(|| engines[index - 1].clone()),
        });
    }
    layout.validate()?;
    Ok(layout)
}

pub fn operator_zoom(viewport: &LabViewport) -> f64 {
    let width_scale = viewport.rect.width as f64 / 1100.0;
    let height_scale = viewport.rect.height as f64 / 700.0;
    width_scale.min(height_scale).clamp(0.5, 1.0)
}

fn validate_session_id(value: &str) -> Result<(), String> {
    if value.is_empty()
        || value.len() > 96
        || !value.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err("session_id Visual Lab содержит недопустимые символы".into());
    }
    Ok(())
}

fn validate_participant_id(value: &str, index: usize) -> Result<(), String> {
    let expected = if index == 0 { "controller".to_string() } else { format!("agent-{index:02}") };
    if value != expected {
        return Err(format!("participant_id {value:?} не соответствует позиции {index}: ожидался {expected:?}"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn engines() -> Vec<String> {
        ["pse", "native", "raster"].into_iter().map(str::to_string).collect()
    }

    fn layout(width: i32, height: i32, dpi: u32) -> LabLayout {
        compute_layout("g-test", 1, Rect::new(0, 0, width, height).unwrap(), dpi, 3, &engines(), None).unwrap()
    }

    #[test]
    fn g01_1920x1080_dpi100_grid_has_expected_tiles() {
        let layout = layout(1920, 1080, 96);
        let controller = &layout.participants[0].viewport;
        assert_eq!(controller.rect, Rect { x: 0, y: 60, width: 960, height: 498 });
        assert_eq!(layout.participants[3].viewport.rect, Rect { x: 960, y: 582, width: 960, height: 498 });
        assert!(layout.validate().is_ok());
    }

    #[test]
    fn g02_1366x768_dpi100_is_deterministic_and_compact() {
        let first = layout(1366, 768, 96);
        let second = layout(1366, 768, 96);
        assert_eq!(first, second);
        assert_eq!(first.participants[0].viewport.rect, Rect { x: 0, y: 60, width: 683, height: 342 });
        assert_eq!(first.participants[1].viewport.rect.x, 683);
        assert!(first.compact_warning.is_some());
    }

    #[test]
    fn g03_2560x1440_dpi125_scales_only_chrome() {
        let layout = layout(2560, 1440, 120);
        assert_eq!(layout.control_height, 45);
        assert_eq!(layout.tile_header_height, 30);
        assert_eq!(layout.participants[0].viewport.rect, Rect { x: 0, y: 75, width: 1280, height: 667 });
        assert!(layout.validate().is_ok());
    }

    #[test]
    fn g04_dpi150_preserves_physical_pixel_boundaries() {
        let layout = layout(1920, 1080, 144);
        assert_eq!(layout.control_height, 54);
        assert_eq!(layout.tile_header_height, 36);
        assert_eq!(layout.participants[0].viewport.rect, Rect { x: 0, y: 90, width: 960, height: 477 });
        assert!(layout.participants.iter().all(|participant| participant.viewport.dpi == 144));
    }

    #[test]
    fn g05_negative_monitor_origin_is_preserved() {
        let layout = compute_layout(
            "g05",
            1,
            Rect::new(-1920, -120, 1920, 1080).unwrap(),
            96,
            3,
            &engines(),
            None,
        ).unwrap();
        assert_eq!(layout.participants[0].viewport.rect.x, -1920);
        assert_eq!(layout.participants[0].viewport.rect.y, -60);
        assert_eq!(layout.participants[3].viewport.rect.right(), 0);
        assert!(layout.validate().is_ok());
    }

    #[test]
    fn g06_odd_sizes_have_stable_remainders() {
        let layout = layout(1367, 769, 96);
        assert_eq!(layout.participants[0].viewport.rect.width, 683);
        assert_eq!(layout.participants[1].viewport.rect.width, 684);
        assert_eq!(layout.participants[0].viewport.tile_rect.height, 366);
        assert_eq!(layout.participants[2].viewport.tile_rect.height, 367);
        assert_eq!(layout.participants[1].viewport.rect.right(), 1367);
        assert_eq!(layout.participants[2].viewport.rect.bottom(), 769);
    }

    #[test]
    fn g07_visible_viewports_never_overlap() {
        for (width, height, dpi) in [(1920, 1080, 96), (1366, 768, 96), (2560, 1440, 120), (1367, 769, 144)] {
            let layout = layout(width, height, dpi);
            for (index, left) in layout.participants.iter().enumerate() {
                for right in layout.participants.iter().skip(index + 1) {
                    assert!(left.viewport.rect.intersection(right.viewport.rect).is_none(), "{left:?} {right:?}");
                }
            }
        }
    }

    #[test]
    fn g08_expand_and_restore_preserves_grid_and_material_identity() {
        let grid = layout(1920, 1080, 96);
        let expanded = compute_layout("g-test", 2, grid.monitor, grid.dpi, 3, &engines(), Some("agent-02")).unwrap();
        assert_eq!(expanded.participants.iter().filter(|participant| participant.viewport.visible).count(), 1);
        assert!(expanded.participants[2].viewport.rect.width > grid.participants[2].viewport.rect.width);
        let restored = compute_layout("g-test", 3, grid.monitor, grid.dpi, 3, &engines(), None).unwrap();
        for (before, after) in grid.participants.iter().zip(&restored.participants) {
            assert_eq!(before.viewport.rect, after.viewport.rect);
            assert_eq!(before.participant_id, after.participant_id);
            assert_eq!(before.engine, after.engine);
        }
    }

    #[test]
    fn g09_monitor_display_target_is_not_rewritten_by_lab_geometry() {
        let physical = Rect::new(-100, 20, 1920, 1080).unwrap();
        let production = DisplayTarget::Monitor { device: r"\\.\DISPLAY2".into(), rect: physical };
        let lab = compute_layout("g09", 1, physical, 96, 3, &engines(), None).unwrap();
        assert_eq!(production.rect(), physical);
        assert!(!production.is_lab());
        assert_eq!(lab.monitor, physical);
        assert_ne!(lab.participants[0].viewport.rect, physical);
    }

    #[test]
    fn g10_invalid_lab_geometry_is_rejected() {
        assert!(Rect::new(0, 0, 0, 1080).is_err());
        assert!(Rect::new(i32::MAX - 5, 0, 10, 10).is_err());
        assert!(compute_layout("bad session", 1, Rect::new(0, 0, 1920, 1080).unwrap(), 96, 3, &engines(), None).is_err());
        assert!(compute_layout("g10", 0, Rect::new(0, 0, 1920, 1080).unwrap(), 96, 3, &engines(), None).is_err());
        assert!(compute_layout("g10", 1, Rect::new(0, 0, 1920, 1080).unwrap(), 96, 4, &engines(), None).is_err());
        let mut invalid = layout(1920, 1080, 96);
        invalid.participants[1].viewport.rect.x -= 1;
        assert!(invalid.validate().is_err());
        let mut overlap = layout(1920, 1080, 96);
        overlap.participants[1].viewport.rect = overlap.participants[0].viewport.rect;
        assert!(overlap.validate().is_err());
    }
}
