use super::{
    area,
    column::divider,
    label_area,
    text::{text, width},
    theme::{LABEL, LEFT, RIGHT, STRONG, TEXT},
};
use egui::{pos2, vec2, Color32, Rect, Ui};

pub enum TabBar {
    /// Flat tabs spread across the top of the sidebar.
    Navigation,
    /// Tabs inside a section, with a fixed gap and rounded hover feedback.
    Inline(f32),
}

/// Names over a line of `color` at `bottom`, which is white under the
/// `chosen` one. Returns the one clicked.
pub fn tabs(
    ui: &Ui,
    baseline: f32,
    (bottom, color): (f32, Color32),
    bar: TabBar,
    names: &[&str],
    chosen: usize,
) -> Option<usize> {
    divider(ui, bottom, color);
    let widths: Vec<_> = names.iter().map(|name| width(ui, name)).collect();
    let gap = match bar {
        TabBar::Navigation => {
            (RIGHT - LEFT - widths.iter().sum::<f32>()) / (names.len() - 1) as f32
        }
        TabBar::Inline(gap) => gap,
    };
    let mut clicked = None;
    let mut x = LEFT;
    for (i, (name, width)) in names.iter().zip(widths).enumerate() {
        if i == chosen {
            let line = Rect::from_min_size(pos2(x, bottom - 1.5), vec2(width, 2.));
            ui.painter().rect_filled(line, 0., STRONG);
        }
        let response = match bar {
            TabBar::Navigation => label_area(ui, name, x, x + width, baseline),
            TabBar::Inline(_) => area(ui, name, x, x + width, baseline),
        };
        let color = match i == chosen {
            _ if matches!(bar, TabBar::Inline(_)) && response.hovered() => TEXT,
            true => STRONG,
            false => LABEL,
        };
        text(ui, x, baseline, name, color);
        if response.clicked() {
            clicked = Some(i);
            ui.ctx().request_repaint();
        }
        x += width + gap;
    }
    clicked
}
