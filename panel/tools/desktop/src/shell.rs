//! The simulator window around the display: the title bar under the system
//! buttons and the status bar. The side panel fills the space on the right.
use crate::{
    canvas::Canvas,
    sidebar::{self, DIVIDER, LABEL, TEXT},
};
use air_display::{Pixel, SIDE};
use egui::{pos2, vec2, Align2, Color32, FontId, Pos2, Rect, Ui, Vec2};

/// The title bar of macOS is as high, so its buttons stand in the middle.
pub const TITLE: f32 = 32.;
const STATUS: f32 = 28.;
/// The dot before the last message.
const DOT: Color32 = Color32::from_rgb(87, 220, 166);
const LCD: f32 = SIDE as f32;
/// The dot of a monitor that stopped answering.
const LOST: Color32 = Color32::from_rgb(232, 170, 70);
/// The display and the side panel at their full size.
const BODY: Vec2 = vec2(LCD + sidebar::WIDTH, LCD);
const BARS: f32 = TITLE + STATUS;
/// The window at first and at its smallest.
pub const SIZE: Vec2 = vec2(BODY.x, BODY.y + BARS);
pub const LEAST: Vec2 = vec2(BODY.x * 0.6, BODY.y * 0.6 + BARS);

/// Where the parts of the window stand, in points. The bars keep their
/// height, the display and the side panel grow with the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    pub size: Vec2,
    /// The size of the display and the side panel, 1 at first.
    pub zoom: f32,
    pub display: Rect,
    pub panel: Rect,
}

impl Layout {
    /// `center` is for a full screen, whose shape the parts cannot fill.
    pub fn new(size: Vec2, center: bool) -> Self {
        let room = vec2(size.x, size.y - BARS).max(vec2(1., 1.));
        let zoom = (room.x / BODY.x).min(room.y / BODY.y);
        let mut from = pos2(0., TITLE);
        if center {
            from += (room - BODY * zoom) / 2.;
        }
        let display = Rect::from_min_size(from, vec2(LCD, LCD) * zoom);
        let panel = Rect::from_min_size(display.right_top(), vec2(sidebar::WIDTH, LCD) * zoom);
        Self {
            size,
            zoom,
            display,
            panel,
        }
    }

    /// Where the status bar meets the right edge of the window.
    pub fn corner(&self) -> Pos2 {
        pos2(self.size.x, self.size.y - STATUS)
    }

    /// `point` of the window is on the title bar.
    pub fn title(&self, point: Pos2) -> bool {
        point.y < TITLE
    }

    /// `point` of the window is on the status bar.
    pub fn status(&self, point: Pos2) -> bool {
        point.y >= self.size.y - STATUS
    }
}

/// The window size that the display and the side panel fill, after the user
/// dragged an edge from `before` to `size`. An edge sets its own side and the
/// other follows, up to `most`.
pub fn fit(size: Vec2, before: Vec2, most: Vec2) -> Vec2 {
    let wide = size.x / BODY.x;
    let high = (size.y - BARS) / BODY.y;
    let same = |a: f32, b: f32| (a - b).abs() < 1.;
    let zoom = if same(size.y, before.y) {
        wide
    } else if same(size.x, before.x) {
        high
    } else {
        wide.min(high)
    };
    let most = (most.x / BODY.x).min((most.y - BARS) / BODY.y);
    let zoom = zoom.min(most).max(LEAST.x / BODY.x);
    (BODY * zoom + vec2(0., BARS)).round()
}

/// What the two bars say.
#[derive(Clone, Default, PartialEq)]
pub struct Bars {
    pub name: String,
    /// The last message of the panel.
    pub event: String,
    /// The screen on the display.
    pub screen: String,
    /// The connection to a monitor on USB, and whether it answers. Empty
    /// while the window shows the demo.
    pub monitor: (String, bool),
}

pub struct Shell {
    canvas: Canvas,
    drawn: Option<(Bars, Layout, u32)>,
}

impl Shell {
    pub fn new() -> Self {
        Self {
            canvas: Canvas::new(),
            drawn: None,
        }
    }

    /// The window without the display and the side panel. `scale` is the
    /// number of physical pixels in a point.
    pub fn draw(&mut self, size: [usize; 2], scale: f32, layout: Layout, bars: Bars) {
        let next = Some((bars, layout, scale.to_bits()));
        if self.drawn != next {
            self.drawn = next;
            if let Some((bars, ..)) = &self.drawn {
                self.canvas
                    .draw(size, scale, |ui| contents(ui, &layout, bars));
            }
        }
    }

    pub fn pixels(&self) -> &[Pixel] {
        &self.canvas.pixels
    }
}

/// Draw text with its middle at `y` and return its end.
fn text(ui: &Ui, x: f32, y: f32, text: &str, color: Color32) -> f32 {
    ui.painter()
        .text(
            pos2(x, y),
            Align2::LEFT_CENTER,
            text,
            FontId::proportional(13.),
            color,
        )
        .right()
}

fn contents(ui: &mut Ui, layout: &Layout, bars: &Bars) {
    let size = layout.size;
    let line = |y| {
        let line = Rect::from_min_size(pos2(0., y), vec2(size.x, 0.75));
        ui.painter().rect_filled(line, 0., DIVIDER);
    };
    line(TITLE - 0.75);
    line(size.y - STATUS);
    // The system draws the window buttons on the left.
    let end = text(ui, 84., TITLE / 2., "Local Air", TEXT);
    if !bars.name.is_empty() {
        let end = text(ui, end + 8., TITLE / 2., "/", LABEL);
        text(ui, end + 8., TITLE / 2., &bars.name, LABEL);
    }
    let y = size.y - STATUS / 2.;
    let screen = ui.painter().text(
        pos2(size.x - 18., y),
        Align2::RIGHT_CENTER,
        &bars.screen,
        FontId::proportional(13.),
        LABEL,
    );
    let mut right = screen;
    let (monitor, answers) = &bars.monitor;
    if !monitor.is_empty() {
        let at = pos2(screen.left() - 24., y);
        let (font, color) = (FontId::proportional(13.), TEXT);
        right = ui
            .painter()
            .text(at, Align2::RIGHT_CENTER, monitor, font, color);
        let dot = if *answers { DOT } else { LOST };
        ui.painter()
            .circle_filled(pos2(right.left() - 10., y), 3.5, dot);
        right.min.x -= 20.;
    }
    if bars.event.is_empty() {
        return;
    }
    ui.painter().circle_filled(pos2(22., y), 3.5, DOT);
    // A long message ends before the name of the screen.
    let room = Rect::from_min_max(pos2(0., 0.), pos2(right.left() - 16., size.y));
    ui.painter().with_clip_rect(room).text(
        pos2(34., y),
        Align2::LEFT_CENTER,
        &bars.event,
        FontId::proportional(13.),
        LABEL,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_edge_resizes_the_window_in_proportion() {
        let most = vec2(3000., 2000.);
        let high = vec2(1620., 1140.);
        assert_eq!(fit(vec2(1620., SIZE.y), SIZE, most), high);
        assert_eq!(fit(vec2(SIZE.x, 1140.), SIZE, most), high);
        // A corner keeps the part inside the dragged size.
        assert_eq!(fit(vec2(1620., 1500.), SIZE, most), high);
        // A size that fits stays, and the limits hold.
        assert_eq!(fit(high, SIZE, most), high);
        assert_eq!(fit(vec2(2900., SIZE.y), SIZE, high), high);
        assert_eq!(fit(vec2(100., SIZE.y), SIZE, most), LEAST.round());
    }

    #[test]
    fn the_parts_fill_a_fitting_window_and_center_on_a_full_screen() {
        let layout = Layout::new(vec2(1620., 1140.), false);
        assert_eq!(layout.zoom, 1.5);
        assert_eq!(layout.display.min, pos2(0., TITLE));
        assert_eq!(layout.panel.max, pos2(1620., 1140. - STATUS));
        let full = Layout::new(vec2(2000., 1140.), true);
        assert_eq!(full.display.left(), 190.);
        assert_eq!(full.panel.right(), 1810.);
    }
}
