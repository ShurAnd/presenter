//! Small line icons drawn in logical points. Both lists use the same geometry.
use eframe::egui::{self, Color32};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Lamp {
    Link, Cache, Transfer, Show, Focus, Sync, Steps, Sound, Restore, Error,
    Chair, Video, External, Menu, File,
}

impl Lamp {
    pub(crate) fn paint(self, painter: &egui::Painter, center: egui::Pos2, color: Color32) {
        use Lamp::*;
        let strokes: &[&[(i8, i8)]] = match self {
            Link => &[&[(-6, 1), (-3,-2), (0,1)], &[(0,-1),(3,-4),(6,-1),(3,2)], &[(-2,2),(2,-2)]],
            Cache => &[&[(-6,-4),(6,-4),(6,4),(-6,4),(-6,-4)], &[(-3,0),(-1,2),(3,-2)]],
            Transfer => &[&[(-6,-2),(5,-2),(2,-5)], &[(6,2),(-5,2),(-2,5)]],
            Show => &[&[(-6,-5),(6,-5),(6,3),(-6,3),(-6,-5)], &[(0,3),(0,6)], &[(-3,6),(3,6)]],
            Focus => &[&[(-6,-1),(-6,-5),(-2,-5)], &[(2,-5),(6,-5),(6,-1)], &[(-6,1),(-6,5),(-2,5)], &[(2,5),(6,5),(6,1)], &[(-1,0),(1,0)]],
            Sync => &[&[(-6,-2),(-2,2),(4,-4)], &[(-1,3),(1,5),(6,0)]],
            Steps => &[&[(-6,4),(-2,4),(-2,0),(2,0),(2,-4),(6,-4)]],
            Sound => &[&[(-6,-2),(-3,-2),(1,-5),(1,5),(-3,2),(-6,2),(-6,-2)], &[(4,-3),(6,0),(4,3)]],
            Restore => &[&[(-5,0),(-3,-4),(2,-5),(5,-2),(5,2),(2,5),(-2,4)], &[(-6,-4),(-5,0),(-1,-1)]],
            Error => &[&[(0,-6),(6,5),(-6,5),(0,-6)], &[(0,-2),(0,1)], &[(0,3),(0,4)]],
            Chair => &[&[(-6,-4),(-3,-1),(0,-5),(3,-1),(6,-4),(4,4),(-4,4),(-6,-4)]],
            Video => &[&[(-4,-5),(5,0),(-4,5),(-4,-5)]],
            External => &[&[(-1,-4),(-5,-4),(-5,5),(4,5),(4,1)], &[(-1,1),(5,-5),(1,-5)], &[(5,-5),(5,-1)]],
            Menu => &[&[(-4,-3),(4,-3)], &[(-4,0),(4,0)], &[(-4,3),(4,3)]],
            File => &[&[(-4,-6),(1,-6),(5,-2),(5,6),(-4,6),(-4,-6)], &[(1,-6),(1,-2),(5,-2)]],
        };
        for path in strokes {
            for pair in path.windows(2) {
                let point = |(x,y): (i8,i8)| center + egui::vec2(f32::from(x), f32::from(y));
                painter.line_segment([point(pair[0]),point(pair[1])], egui::Stroke::new(1.4_f32, color));
            }
        }
    }
}

pub(crate) fn matches_name(name: &str, folded_query: &str) -> bool {
    folded_query.is_empty() || name.to_lowercase().contains(folded_query)
}

#[cfg(test)]
mod tests {
    #[test]
    fn search_handles_cyrillic_names_and_empty_query() {
        assert!(super::matches_name("Зал Б.pdf", "зал б"));
        assert!(super::matches_name("Зал Б.pdf", ""));
        assert!(!super::matches_name("Зал Б.pdf", "холл"));
    }
}
