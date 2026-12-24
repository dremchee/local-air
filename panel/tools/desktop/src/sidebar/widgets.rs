//! The controls of the side panel. Each one is drawn at a fixed place given
//! by the baseline of its text, in points from the top left of the panel.
use crate::{canvas::BACKGROUND, log::Entry};
use air_ui::color;
use egui::{
    pos2, text::LayoutJob, vec2, Align2, Color32, CornerRadius, FontId, Frame, Galley, Id,
    PointerButton, Popup, PopupCloseBehavior, Pos2, Rect, RectAlign, Response, Sense, Stroke,
    StrokeKind, TextFormat, Ui, Vec2,
};
use std::{ops::RangeInclusive, sync::Arc};

pub const WIDTH: f32 = 360.;
pub const LEFT: f32 = 24.;
pub const RIGHT: f32 = 336.;
/// The end of a value with a chevron after it.
const VALUE: f32 = 312.;
/// From the baseline up to the middle of the text.
const MIDDLE: f32 = 5.;
const RAIL: f32 = 222.;
const KNOB: f32 = 6.;
const SIZE: f32 = 14.;
const LINE: f32 = 24.;
const OPTION: f32 = 30.;

pub const DIVIDER: Color32 = Color32::from_rgb(57, 57, 57);
pub const FAINT: Color32 = Color32::from_rgb(41, 41, 41);
pub const LABEL: Color32 = Color32::from_rgb(161, 161, 161);
pub const NAME: Color32 = Color32::from_rgb(215, 215, 215);
pub const TEXT: Color32 = Color32::from_rgb(241, 241, 241);
const ON: Color32 = Color32::from_rgb(235, 235, 235);
const FILL: Color32 = Color32::from_rgb(222, 222, 222);
const TRACK: Color32 = Color32::from_rgb(80, 80, 80);

fn layout(ui: &Ui, text: &str, color: Color32, width: f32, size: f32) -> Arc<Galley> {
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    let mut format = TextFormat::simple(FontId::proportional(size), color);
    format.line_height = Some(LINE);
    job.append(text, 0., format);
    ui.painter().layout_job(job)
}

fn paint(ui: &Ui, galley: Arc<Galley>, x: f32, baseline: f32, color: Color32) {
    let ascent = galley
        .rows
        .first()
        .and_then(|row| row.glyphs.first().map(|glyph| row.pos.y + glyph.pos.y))
        .unwrap_or_default();
    ui.painter()
        .galley(pos2(x, baseline - ascent), galley, color);
}

/// The parts of a line. Roboto has no "₂", so a small lowered digit stands
/// for the one at the end of CO₂.
fn parts(ui: &Ui, text: &str, color: Color32) -> (Arc<Galley>, Option<Arc<Galley>>) {
    let line = |text, size| layout(ui, text, color, f32::INFINITY, size);
    match text.strip_suffix('₂') {
        Some(text) => (line(text, SIZE), Some(line("2", 10.))),
        None => (line(text, SIZE), None),
    }
}

/// Draw one line from `x`.
pub fn text(ui: &Ui, x: f32, baseline: f32, text: &str, color: Color32) {
    let (line, digit) = parts(ui, text, color);
    if let Some(digit) = digit {
        paint(ui, digit, x + line.size().x, baseline + 2.5, color);
    }
    paint(ui, line, x, baseline, color);
}

pub fn width(ui: &Ui, text: &str) -> f32 {
    let (line, digit) = parts(ui, text, TEXT);
    line.size().x + digit.map_or(0., |digit| digit.size().x)
}

/// Draw one line that ends at `right`.
pub fn text_right(ui: &Ui, right: f32, baseline: f32, value: &str, color: Color32) {
    text(ui, right - width(ui, value), baseline, value, color);
}

/// Draw text from `x` to the right edge and return the baseline of its last
/// line.
pub fn wrapped(ui: &Ui, x: f32, baseline: f32, text: &str, color: Color32) -> f32 {
    let galley = layout(ui, text, color, RIGHT - x, SIZE);
    let more = galley.rows.len().saturating_sub(1) as f32;
    paint(ui, galley, x, baseline, color);
    baseline + more * LINE
}

/// An entry of the log at `top`: the time and the module, and below them as
/// much of the message as fits, or all of them when `open`. Returns the
/// height and whether it was clicked.
pub fn log_entry(ui: &Ui, id: usize, top: f32, entry: &Entry, open: bool) -> (f32, bool) {
    const FROM: f32 = LEFT + 56.;
    /// Above the text and below it.
    const PAD: f32 = 10.;
    let line = |text: &str, rows| {
        let mut job = LayoutJob::default();
        job.wrap.max_width = RIGHT - FROM;
        job.wrap.max_rows = rows;
        job.wrap.break_anywhere = rows == 1;
        let mut format = TextFormat::simple(FontId::proportional(12.), LABEL);
        format.line_height = Some(16.);
        job.append(text, 0., format);
        ui.painter().layout_job(job)
    };
    let area_name = line(&entry.area, 1);
    let message = line(&entry.message, if open { usize::MAX } else { 1 });
    let first = top + PAD;
    let second = first + area_name.size().y + 2.;
    let height = second - top + message.size().y + PAD;
    let area = Rect::from_min_size(pos2(LEFT, top), vec2(RIGHT - LEFT, height));
    let response = ui.interact(area, Id::new(("log", id)), Sense::click());
    let paint = |x, y, galley, color| {
        ui.painter()
            .galley_with_override_text_color(pos2(x, y), galley, color);
    };
    let quiet = if response.hovered() { TEXT } else { LABEL };
    paint(LEFT, first, line(&entry.time, 1), LABEL);
    paint(FROM, first, area_name, NAME);
    paint(FROM, second, message, quiet);
    (height, response.clicked())
}

/// A line across the panel.
pub fn divider(ui: &Ui, y: f32, color: Color32) {
    let line = Rect::from_min_size(pos2(0., y), vec2(WIDTH, 0.75));
    ui.painter().rect_filled(line, 0., color);
}

/// A line between the rows of a group, with the margins of their text.
pub fn separator(ui: &Ui, y: f32) {
    let line = Rect::from_min_max(pos2(LEFT, y), pos2(RIGHT, y + 0.75));
    ui.painter().rect_filled(line, 0., FAINT);
}

fn chevron(ui: &Ui, center: Pos2, down: bool, size: f32, stroke: Stroke) {
    let points = if down {
        [vec2(-6., -3.), vec2(0., 3.), vec2(6., -3.)]
    } else {
        [vec2(-3., -6.), vec2(3., 0.), vec2(-3., 6.)]
    };
    let points = points.map(|p: Vec2| center + p * size);
    ui.painter().line(points.to_vec(), stroke);
}

/// The clickable area around a line of text.
fn area(ui: &Ui, id: &str, from: f32, to: f32, baseline: f32) -> Response {
    let rect = Rect::from_x_y_ranges(
        from - 8.0..=to + 8.,
        baseline - MIDDLE - 16.0..=baseline - MIDDLE + 16.,
    );
    // Two things may share a name, a tab and a group or two screens of an
    // add-on, so the place tells them apart. It is counted from the top of
    // the list, which scrolling moves along.
    let place = (from as i32, (baseline - ui.max_rect().top()) as i32);
    ui.interact(rect, Id::new((id, place)), Sense::click())
}

/// The name of a group with a chevron that folds it, at the right edge. True
/// on a click.
pub fn heading(ui: &Ui, baseline: f32, name: &str, color: Color32, open: bool) -> bool {
    let response = area(ui, name, LEFT, RIGHT, baseline);
    let shown = if response.hovered() { TEXT } else { color };
    let stroke = Stroke::new(1.33_f32, if response.hovered() { TEXT } else { LABEL });
    chevron(ui, pos2(330., baseline - MIDDLE), open, 0.667, stroke);
    text(ui, LEFT, baseline, name, shown);
    response.clicked()
}

/// A tab. True on a click.
pub fn link(ui: &Ui, x: f32, baseline: f32, name: &str, color: Color32) -> bool {
    let end = x + width(ui, name);
    let response = area(ui, name, x, end, baseline);
    let color = if response.hovered() { TEXT } else { color };
    text(ui, x, baseline, name, color);
    response.clicked()
}

/// The look of a button, as on the display.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Style {
    /// The next step, or the chosen one of several.
    Primary,
    Secondary,
    Destructive,
    /// It does nothing now.
    Disabled,
}

/// The height of a button and the room between two of them.
pub const BUTTON: f32 = 32.;
pub const GAP: f32 = 8.;

/// As much of `text` as fits into `room`.
pub fn elided(ui: &Ui, text: &str, color: Color32, room: f32) -> Arc<Galley> {
    let mut job = LayoutJob::simple_singleline(text.into(), FontId::proportional(SIZE), color);
    job.wrap.max_width = room;
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    ui.painter().layout_job(job)
}

/// A button in `rect`. True on a click.
pub fn button(ui: &Ui, rect: Rect, name: &str, style: Style) -> bool {
    face(ui, rect, name, style).clicked()
}

/// A button that opens a list of actions, each with whether it can be
/// chosen now. Returns the place of the one picked.
pub fn actions(ui: &Ui, rect: Rect, name: &str, items: &[(&str, bool)]) -> Option<usize> {
    let response = face(ui, rect, name, Style::Secondary);
    let at = pos2(rect.right() - 16., rect.center().y);
    chevron(ui, at, true, 0.625, Stroke::new(1.19_f32, NAME));
    list(&response, None, items, false)
}

fn face(ui: &Ui, rect: Rect, name: &str, style: Style) -> Response {
    let enabled = style != Style::Disabled;
    // Scrolling moves the button along with the top of its list.
    let place = (
        rect.left() as i32,
        (rect.top() - ui.max_rect().top()) as i32,
    );
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = ui.interact(rect, Id::new(("button", name, place)), sense);
    let (fill, ink) = match style {
        Style::Primary => (color::ACCENT, color::ON_ACCENT),
        Style::Secondary => (color::SURFACE, color::TEXT),
        Style::Destructive => (color::DANGER, color::ON_DANGER),
        Style::Disabled => (color::TRACK_DISABLED, color::MUTED),
    };
    let fill = match (style, enabled && response.hovered()) {
        (_, false) => fill,
        (Style::Primary, true) => color::KEY_FLASH_SELECTED,
        (_, true) => fill.gamma_multiply(1.) + Color32::from_additive_luminance(14),
    };
    ui.painter().rect_filled(rect, 4., fill);
    let line = elided(ui, name, ink, rect.width() - 20.);
    let at = Align2::CENTER_CENTER.anchor_size(rect.center(), line.size());
    ui.painter().galley(at.min, line, ink);
    response
}

/// The place `i` of `count` equal buttons side by side, with their middle
/// at `y`.
pub fn cell(i: usize, count: usize, y: f32) -> Rect {
    let wide = (RIGHT - LEFT - GAP * (count - 1) as f32) / count as f32;
    let from = pos2(LEFT + (wide + GAP) * i as f32, y - BUTTON / 2.);
    Rect::from_min_size(from, vec2(wide, BUTTON))
}

/// A folder to click. True on a click.
pub fn folder(ui: &Ui, center: Pos2) -> bool {
    let area = Rect::from_center_size(center, vec2(32., 32.));
    let response = ui.interact(area, Id::new("folder"), Sense::click());
    let color = if response.hovered() { TEXT } else { LABEL };
    let outline = [
        vec2(-8., -5.),
        vec2(-6.5, -6.5),
        vec2(-2.5, -6.5),
        vec2(-0.5, -4.5),
        vec2(6.5, -4.5),
        vec2(8., -3.),
        vec2(8., 5.),
        vec2(6.5, 6.5),
        vec2(-6.5, 6.5),
        vec2(-8., 5.),
    ];
    let outline = outline.map(|p| center + p).to_vec();
    let stroke = Stroke::new(1.4_f32, color);
    ui.painter().add(egui::Shape::closed_line(outline, stroke));
    response.clicked()
}

/// The chosen option at the right edge. A click opens the list. Returns the
/// option picked now, the shown one included, so that a finished state can be
/// started again.
pub fn menu(ui: &Ui, id: &str, baseline: f32, current: &str, options: &[&str]) -> Option<usize> {
    // A choice that is not among the options stands last, under a line.
    let other = !options.contains(&current);
    let from = VALUE - width(ui, current);
    let response = area(ui, &format!("{id} menu"), from, RIGHT, baseline);
    let color = if response.hovered() {
        Color32::WHITE
    } else {
        TEXT
    };
    text(ui, from, baseline, current, color);
    let stroke = Stroke::new(1.19_f32, NAME);
    chevron(ui, pos2(330., baseline - MIDDLE), true, 0.625, stroke);
    let mut items: Vec<_> = options.iter().map(|option| (*option, true)).collect();
    if other {
        items.push((current, true));
    }
    list(&response, Some(current), &items, other).filter(|picked| *picked < options.len())
}

/// The list that a click on `response` opens. `current` is the chosen item
/// with a tick, a list of actions has none, and an item with `false` only tells something.
fn list(
    response: &Response,
    current: Option<&str>,
    items: &[(&str, bool)],
    last_apart: bool,
) -> Option<usize> {
    let mut picked = None;
    Popup::menu(response)
        .align(RectAlign::BOTTOM_END)
        // Near the bottom it opens upwards.
        .align_alternatives(&[RectAlign::TOP_END])
        .gap(2.)
        .close_behavior(PopupCloseBehavior::CloseOnClick)
        .frame(
            Frame::new()
                .fill(Color32::from_rgb(24, 24, 24))
                .stroke(Stroke::new(1_f32, DIVIDER))
                .corner_radius(4)
                .inner_margin(4.),
        )
        .show(|ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let wide = items.iter().map(|(item, _)| width(ui, item));
            let room = if current.is_some() { 24. } else { 0. };
            let wide = wide.fold(0., f32::max) + 28. + room;
            for (i, (item, enabled)) in items.iter().enumerate() {
                if last_apart && i + 1 == items.len() {
                    let (gap, _) = ui.allocate_exact_size(vec2(wide, 9.), Sense::hover());
                    let line = Stroke::new(1_f32, DIVIDER);
                    ui.painter().hline(gap.x_range(), gap.center().y, line);
                }
                let (rect, response) = ui.allocate_exact_size(vec2(wide, OPTION), Sense::click());
                let lit = *enabled && response.hovered();
                if lit {
                    ui.painter().rect_filled(rect, 3., FAINT);
                }
                let color = match current {
                    _ if !enabled => TRACK,
                    _ if lit => Color32::WHITE,
                    Some(current) if *item != current => LABEL,
                    _ => TEXT,
                };
                let baseline = rect.center().y + MIDDLE;
                text(ui, rect.left() + 14., baseline, item, color);
                if current == Some(*item) {
                    let at = pos2(rect.right() - 16., rect.center().y);
                    tick(ui, at, color);
                }
                if response.clicked() && *enabled {
                    picked = Some(i);
                }
            }
        });
    picked
}

/// A rail with a round knob, `y` at its middle. Returns the value under the
/// pointer while it is held, rounded to `step`.
pub fn slider(
    ui: &Ui,
    id: &str,
    y: f32,
    value: f64,
    range: RangeInclusive<f64>,
    step: f64,
    enabled: bool,
) -> Option<f64> {
    let rail = Rect::from_min_size(pos2(LEFT, y - 1.), vec2(RAIL, 2.));
    ui.painter()
        .rect_filled(rail, 0., if enabled { TRACK } else { FAINT });
    if !enabled {
        return None;
    }
    let (low, high) = (*range.start(), *range.end());
    let (start, length) = (LEFT + KNOB, RAIL - 2. * KNOB);
    let touch = rail.expand2(vec2(KNOB, 12.));
    let response = ui.interact(
        touch,
        Id::new(format!("{id} slider")),
        Sense::click_and_drag(),
    );
    let mut shown = value;
    let mut moved = None;
    if response.is_pointer_button_down_on() || response.dragged_by(PointerButton::Primary) {
        if let Some(at) = response.interact_pointer_pos() {
            let part = f64::from(((at.x - start) / length).clamp(0., 1.));
            shown = ((low + part * (high - low)) / step).round() * step;
            moved = (shown != value).then_some(shown);
        }
    }
    let part = ((shown - low) / (high - low)).clamp(0., 1.) as f32;
    let knob = pos2(start + part * length, y);
    ui.painter()
        .rect_filled(Rect::from_min_max(rail.min, pos2(knob.x, y + 1.)), 0., FILL);
    let color = if response.hovered() || response.dragged() {
        Color32::WHITE
    } else {
        ON
    };
    ui.painter().circle_filled(knob, KNOB, color);
    moved
}

fn tick(ui: &Ui, center: Pos2, color: Color32) {
    let points = [vec2(4.3, -3.), vec2(-1.6, 3.), vec2(-4.3, 0.3)].map(|p| center + p);
    ui.painter()
        .line(points.to_vec(), Stroke::new(1.5_f32, color));
}

/// A name with a box at the right edge. True on a click.
pub fn checkbox(ui: &Ui, baseline: f32, name: &str, on: bool) -> bool {
    text(ui, LEFT, baseline, name, LABEL);
    let response = area(ui, name, LEFT, RIGHT, baseline);
    let middle = pos2(RIGHT - 7.67, baseline - MIDDLE);
    let square = Align2::CENTER_CENTER.anchor_size(middle, vec2(15.33, 15.33));
    let corners = CornerRadius::same(3);
    if on {
        ui.painter().rect_filled(square, corners, ON);
        tick(ui, middle, BACKGROUND);
    } else {
        let color = if response.hovered() { TEXT } else { LABEL };
        ui.painter().rect_stroke(
            square,
            corners,
            Stroke::new(1_f32, color),
            StrokeKind::Inside,
        );
    }
    response.clicked()
}
