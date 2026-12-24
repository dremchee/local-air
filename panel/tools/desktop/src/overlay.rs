//! The notices over the window, in its bottom right corner. They keep their
//! size when the display and the side panel grow.
use crate::{
    canvas::Canvas,
    notice::{Kind, Notice, Topic},
    sidebar::{button, Style, BUTTON, LABEL, TEXT},
};
use air_display::Pixel;
use air_ui::color;
use egui::{
    pos2, text::LayoutJob, vec2, Color32, Event, FontId, Id, Pos2, Rect, Sense, Stroke, StrokeKind,
    TextFormat, Ui, Vec2,
};
use std::time::Instant;

/// Room for the longest notices, of which there are three at most.
const SIZE: Vec2 = vec2(340., 460.);
/// To the edge of the window and to the status bar.
const MARGIN: f32 = 16.;
const GAP: f32 = 8.;
/// The start of the text, after the mark.
const FROM: f32 = 44.;
const BORDER: Color32 = Color32::from_rgb(80, 80, 80);

/// What the user did to a notice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Touched {
    Close,
    Logs,
}

pub struct Overlay {
    canvas: Canvas,
    drawn: Vec<Notice>,
    scale: f32,
    /// Where the notices stand on the canvas.
    places: Vec<Rect>,
    /// The pointer is over one of them.
    over: bool,
}

impl Overlay {
    pub fn new() -> Self {
        Self {
            canvas: Canvas::transparent(),
            drawn: Vec::new(),
            scale: 0.,
            places: Vec::new(),
            over: false,
        }
    }

    /// The corner of the canvas in a window whose status bar starts at
    /// `corner`.
    fn origin(corner: Pos2) -> Pos2 {
        corner - vec2(MARGIN, MARGIN) - SIZE
    }

    /// The pointer moved in the window. True while it is over a notice.
    pub fn moved(&mut self, point: Pos2, corner: Pos2) -> bool {
        let at = (point - Self::origin(corner)).to_pos2();
        let over = self.places.iter().any(|place| place.contains(at));
        if over {
            self.canvas.input(Event::PointerMoved(at));
        } else {
            self.left();
        }
        self.over = over;
        over
    }

    /// The pointer is somewhere else.
    pub fn left(&mut self) {
        if std::mem::take(&mut self.over) {
            self.canvas.input(Event::PointerGone);
        }
    }

    /// A press or a release. True when it belongs to a notice.
    pub fn pressed(&mut self, point: Pos2, corner: Pos2, pressed: bool) -> bool {
        if !self.moved(point, corner) {
            return false;
        }
        self.canvas.input(Event::PointerButton {
            pos: (point - Self::origin(corner)).to_pos2(),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        });
        true
    }

    /// The pointer is over a notice, which waits for it.
    pub fn held(&self) -> bool {
        self.over
    }

    pub fn pending(&self, now: Instant) -> bool {
        !self.places.is_empty() && self.canvas.pending(now)
    }

    /// Draw the notices, the newest one at the bottom. Returns what the user
    /// clicked.
    pub fn draw(&mut self, scale: f32, notices: &[Notice]) -> Option<(Topic, Touched)> {
        let same = self.drawn == notices && self.scale == scale;
        if same && !self.pending(Instant::now()) {
            return None;
        }
        self.drawn = notices.to_vec();
        self.scale = scale;
        let size = Self::pixels(scale);
        let mut touched = None;
        let places = &mut self.places;
        self.canvas.draw(size, scale, |ui| {
            places.clear();
            let mut bottom = SIZE.y;
            for notice in notices.iter().rev() {
                let (place, click) = paint(ui, bottom, notice);
                bottom = place.top() - GAP;
                places.push(place);
                touched = touched.or(click.map(|click| (notice.topic, click)));
            }
        });
        if notices.is_empty() {
            self.over = false;
        }
        touched
    }

    fn pixels(scale: f32) -> [usize; 2] {
        [SIZE.x, SIZE.y].map(|side| (side * scale).round() as usize)
    }

    /// Lay the notices over a window of `width` pixels.
    pub fn blend(&self, buffer: &mut [u32], width: usize, corner: Pos2) {
        if self.places.is_empty() {
            return;
        }
        let from = Self::origin(corner) * self.scale;
        let (left, top) = (from.x.round() as isize, from.y.round() as isize);
        let wide = Self::pixels(self.scale)[0].max(1);
        for (i, [b, g, r, a]) in self.canvas.pixels.iter().copied().enumerate() {
            let x = left + (i % wide) as isize;
            let y = top + (i / wide) as isize;
            // A small window cuts the canvas, which is mostly empty there.
            if a == 0 || x < 0 || y < 0 || x as usize >= width {
                continue;
            }
            let Some(to) = buffer.get_mut(y as usize * width + x as usize) else {
                continue;
            };
            let below = to.to_le_bytes();
            let mix = |over: u8, below: u8| {
                let through = u16::from(below) * (255 - u16::from(a)) / 255;
                over.saturating_add(through as u8)
            };
            let [bb, bg, br, _]: Pixel = below;
            *to = u32::from_le_bytes([mix(b, bb), mix(g, bg), mix(r, br), 0]);
        }
    }
}

fn mark(ui: &Ui, center: Pos2, kind: Kind) {
    let color = match kind {
        Kind::Success => color::SUCCESS,
        Kind::Info => color::INFO_BRIGHT,
        Kind::Warning => color::WARNING,
        Kind::Error => color::ERROR_TEXT,
    };
    let p = ui.painter();
    let stroke = Stroke::new(1.5_f32, color);
    p.circle_stroke(center, 8., stroke);
    let line = |points: &[Vec2]| {
        p.line(points.iter().map(|v| center + *v).collect(), stroke);
    };
    match kind {
        Kind::Success => line(&[vec2(-3.5, 0.3), vec2(-1., 2.8), vec2(3.5, -2.5)]),
        Kind::Error => {
            line(&[vec2(-2.8, -2.8), vec2(2.8, 2.8)]);
            line(&[vec2(2.8, -2.8), vec2(-2.8, 2.8)]);
        }
        Kind::Warning => {
            line(&[vec2(0., -4.), vec2(0., 0.8)]);
            p.circle_filled(center + vec2(0., 3.6), 1., color);
        }
        Kind::Info => {
            line(&[vec2(0., -0.8), vec2(0., 4.)]);
            p.circle_filled(center + vec2(0., -3.6), 1., color);
        }
    }
}

/// A notice that ends at `bottom`. An error leads to the log.
fn paint(ui: &Ui, bottom: f32, notice: &Notice) -> (Rect, Option<Touched>) {
    let error = notice.kind == Kind::Error;
    let mut job = LayoutJob::default();
    // The end of a long message is in the log.
    job.wrap.max_rows = 4;
    job.wrap.max_width = SIZE.x - FROM - 40.;
    let mut format = TextFormat::simple(FontId::proportional(14.), TEXT);
    format.line_height = Some(20.);
    job.append(&notice.text, 0., format);
    let p = ui.painter();
    let words = p.layout_job(job);
    let action = if error { BUTTON + 10. } else { 0. };
    let height = words.size().y + 24. + action;
    let rect = Rect::from_min_max(pos2(0., bottom - height), pos2(SIZE.x, bottom));
    let border = Stroke::new(1_f32, BORDER);
    p.rect(rect, 4., color::SURFACE, border, StrokeKind::Inside);
    mark(ui, rect.min + vec2(22., 22.), notice.kind);
    p.galley(rect.min + vec2(FROM, 12.), words, TEXT);
    let cross = rect.right_top() + vec2(-20., 22.);
    let close = Rect::from_center_size(cross, vec2(32., 32.));
    let close = ui.interact(close, Id::new(("close", notice.topic)), Sense::click());
    let ink = if close.hovered() { TEXT } else { LABEL };
    for x in [-4., 4.] {
        let ends = [cross + vec2(x, -4.), cross + vec2(-x, 4.)];
        p.line_segment(ends, Stroke::new(1.5_f32, ink));
    }
    if close.clicked() {
        return (rect, Some(Touched::Close));
    }
    let at = rect.left_bottom() + vec2(FROM, -BUTTON - 12.);
    let logs = Rect::from_min_size(at, vec2(104., BUTTON));
    let open = error && button(ui, logs, "Open Logs", Style::Primary);
    (rect, open.then_some(Touched::Logs))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notice::Notices;

    /// Where the status bar of a window meets its right edge.
    const CORNER: Pos2 = pos2(1080., 752.);

    fn click(overlay: &mut Overlay, at: Pos2, list: &[Notice]) -> Option<(Topic, Touched)> {
        // The pointer comes first and the button lights up.
        if overlay.moved(at, CORNER) {
            overlay.draw(1., list);
        }
        let mut touched = None;
        for pressed in [true, false] {
            if !overlay.pressed(at, CORNER, pressed) {
                return None;
            }
            touched = touched.or(overlay.draw(1., list));
        }
        touched
    }

    #[test]
    fn a_notice_is_closed_and_an_error_leads_to_the_log() {
        let mut notices = Notices::default();
        notices.show(Topic::Build, Kind::Error, "The build failed");
        let list = notices.list();
        let mut overlay = Overlay::new();
        overlay.draw(1., list);
        // It ends at 1064, 736 and is 86 high.
        let close = pos2(1044., 672.);
        assert_eq!(
            click(&mut overlay, close, list),
            Some((Topic::Build, Touched::Close))
        );
        let logs = pos2(800., 708.);
        assert_eq!(
            click(&mut overlay, logs, list),
            Some((Topic::Build, Touched::Logs))
        );
        // The rest of it keeps clicks and time, the window next to it does not.
        assert_eq!(click(&mut overlay, pos2(900., 672.), list), None);
        assert!(overlay.held());
        assert!(!overlay.pressed(pos2(900., 640.), CORNER, true));
        assert!(!overlay.held());
    }

    #[test]
    fn only_the_notice_covers_the_window() {
        let mut notices = Notices::default();
        notices.show(Topic::Monitor, Kind::Info, "Disconnected");
        let mut overlay = Overlay::new();
        overlay.draw(1., notices.list());
        let mut window = vec![0x0012_3456; 1080 * 780];
        overlay.blend(&mut window, 1080, CORNER);
        let at = |x: usize, y: usize| window[y * 1080 + x];
        assert_eq!(at(1040, 640), 0x0012_3456);
        // The corner is round.
        assert_eq!(at(1063, 735), 0x0012_3456);
        assert_eq!(at(900, 730), 0x0029_2c2e);
        assert!(overlay.draw(1., &[]).is_none());
        let before = window.clone();
        overlay.blend(&mut window, 1080, CORNER);
        assert_eq!(window, before);
    }
}
