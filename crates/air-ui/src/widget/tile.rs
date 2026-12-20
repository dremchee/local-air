//! A settings menu tile: an icon and a title of at most two lines.
use crate::{color, icon::Icon, layout, text};
use egui::{pos2, vec2, Color32, FontId, Painter, Rect};

const ICON_X: f32 = 27.;
const ICON_SIZE: f32 = 40.;
const LABEL_X: f32 = ICON_X + ICON_SIZE + 19.;
/// The widest a line of the title may be.
pub const LABEL_WIDTH: f32 = 222.;

pub struct MenuTile<'a> {
    pub title: &'a str,
    /// Drawn at 40 × 40 px whatever its own size.
    pub icon: Icon,
}

impl MenuTile<'_> {
    pub fn paint(&self, p: &Painter, tile: Rect) {
        p.rect_filled(tile, layout::RADIUS, color::SURFACE);
        p.image(
            self.icon.texture,
            Rect::from_min_size(
                pos2(tile.left() + ICON_X, tile.center().y - ICON_SIZE / 2.),
                vec2(ICON_SIZE, ICON_SIZE),
            ),
            Rect::from_min_max(egui::Pos2::ZERO, pos2(1., 1.)),
            self.icon.tint,
        );
        let label = p.layout_no_wrap(
            label(p, self.title),
            FontId::proportional(text::LABEL),
            color::TEXT,
        );
        p.galley(
            pos2(tile.left() + LABEL_X, tile.center().y - label.size().y / 2.),
            label,
            color::TEXT,
        );
    }
}

/// The width of one line of a tile title.
pub fn label_width(p: &Painter, line: &str) -> f32 {
    p.layout_no_wrap(
        line.to_owned(),
        FontId::proportional(text::LABEL),
        Color32::WHITE,
    )
    .size()
    .x
}

/// Shorten a line that is too wide and end it with an ellipsis.
fn ellipsize(p: &Painter, line: &str) -> String {
    let mut chars: Vec<char> = line.chars().collect();
    loop {
        let text: String = chars.iter().collect::<String>().trim_end().to_owned() + "…";
        if chars.is_empty() || label_width(p, &text) <= LABEL_WIDTH {
            return text;
        }
        chars.pop();
    }
}

/// Every tile title uses one size. Words wrap onto at most two lines, and a
/// line that still does not fit ends with an ellipsis.
pub fn label(p: &Painter, title: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    for word in title.split_whitespace() {
        match lines.last_mut() {
            Some(line) if label_width(p, &format!("{line} {word}")) <= LABEL_WIDTH => {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(word.to_owned()),
        }
    }
    let more = lines.len() > 2;
    lines.truncate(2);
    let last = lines.len().saturating_sub(1);
    for (index, line) in lines.iter_mut().enumerate() {
        if (more && index == last) || label_width(p, line) > LABEL_WIDTH {
            *line = ellipsize(p, line);
        }
    }
    lines.join("\n")
}
