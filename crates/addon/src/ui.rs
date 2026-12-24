//! The controls and the layout of the firmware's own pages: the same sizes and
//! colors, drawn from the commands of the canvas.

use crate::{Canvas, Color};

/// The side margin of page content.
pub const MARGIN: f32 = 30.;
/// The height of a row and of a button.
pub const ROW: f32 = 80.;
/// The gap between rows, buttons and other neighbours.
pub const GAP: f32 = 20.;
/// From the edge of a row to its text or control.
pub const INSET: f32 = 30.;
/// The corner radius of rows and buttons.
pub const RADIUS: f32 = 24.;
/// The size of the text of rows and buttons. Longer text shrinks from it.
pub const LABEL: f32 = 30.;

/// The display behind a page.
pub const BACKGROUND: Color = Color::rgb(19, 21, 22);
/// A raised row or a button.
pub const SURFACE: Color = Color::rgb(41, 44, 46);
/// A value next to a name.
pub const MUTED: Color = Color::rgb(161, 166, 168);
const SEGMENT: Color = Color::rgb(190, 190, 190);
const DANGER: Color = Color::rgb(73, 35, 54);
const ON_DANGER: Color = Color::rgb(255, 151, 155);

/// A rectangle of a page, cut into the places of its controls.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Area {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// The content of a page: under the header, within the margins.
    pub const fn page() -> Self {
        Self::new(
            MARGIN,
            crate::TOP,
            720. - 2. * MARGIN,
            720. - crate::TOP - MARGIN,
        )
    }

    pub fn center(self) -> [f32; 2] {
        [self.x + self.width / 2., self.y + self.height / 2.]
    }

    pub fn inset(self, by: f32) -> Self {
        Self::new(
            self.x + by,
            self.y + by,
            self.width - 2. * by,
            self.height - 2. * by,
        )
    }

    /// Take `height` from the top. What is left starts a [`GAP`] below.
    pub fn take_top(&mut self, height: f32) -> Self {
        let top = Self::new(self.x, self.y, self.width, height);
        self.y += height + GAP;
        self.height -= height + GAP;
        top
    }

    /// Take `height` from the bottom, as for the buttons of a page.
    pub fn take_bottom(&mut self, height: f32) -> Self {
        self.height -= height + GAP;
        Self::new(self.x, self.y + self.height + GAP, self.width, height)
    }

    /// `N` columns of equal width, a [`GAP`] apart.
    pub fn columns<const N: usize>(self) -> [Self; N] {
        let width = (self.width - GAP * (N as f32 - 1.)) / N as f32;
        std::array::from_fn(|i| {
            Self::new(
                self.x + (width + GAP) * i as f32,
                self.y,
                width,
                self.height,
            )
        })
    }
}

/// The smallest size a value of a row shrinks to.
const SMALLEST: f32 = 24.;

/// How a button looks: the action of the page, another one, or one that
/// removes something.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Button {
    #[default]
    Secondary,
    Primary,
    Destructive,
}

impl Canvas<'_> {
    /// The size, at most `size`, at which `text` is no wider than `width`.
    pub fn fit(&self, size: f32, width: f32, text: &str) -> f32 {
        let wide = self.width(size, text);
        match wide > width && width > 0. {
            true => size * width / wide,
            false => size,
        }
    }

    /// `text`, cut to what fits in `width` while it can still be read.
    fn shorten(&self, width: f32, text: &str) -> String {
        if self.width(SMALLEST, text) <= width {
            return text.into();
        }
        let mut short: String = text.into();
        while short.pop().is_some() && self.width(SMALLEST, &format!("{short}…")) > width {}
        format!("{short}…")
    }

    fn label(&mut self, at: [f32; 2], color: Color, width: f32, text: &str) {
        let size = self.fit(LABEL, width, text);
        self.text(at[0], at[1], size, color, text);
    }

    fn label_left(&mut self, x: f32, y: f32, color: Color, width: f32, text: &str) {
        let size = self.fit(LABEL, width, text);
        self.text_left(x, y, size, color, text);
    }

    fn surface(&mut self, area: Area, color: Color) {
        self.rect(area.x, area.y, area.width, area.height, RADIUS, color);
    }

    /// Whether the finger tapped inside `area`.
    pub fn tapped(&self, area: Area) -> bool {
        self.tapped_in(area.x, area.y, area.width, area.height)
    }

    /// A button with a label. True when the finger tapped it.
    pub fn action(&mut self, area: Area, style: Button, text: &str) -> bool {
        let (fill, ink) = match style {
            Button::Primary => (Color::WHITE, BACKGROUND),
            Button::Secondary => (SURFACE, Color::WHITE),
            Button::Destructive => (DANGER, ON_DANGER),
        };
        self.surface(area, fill);
        let inset = (area.width * 0.06).min(INSET);
        self.label(area.center(), ink, area.width - 2. * inset, text);
        self.tapped(area)
    }

    /// A name and a muted value on a raised row, with nothing to open.
    pub fn info_row(&mut self, area: Area, name: &str, value: &str) {
        self.surface(area, SURFACE);
        self.row(area, area.width - INSET, name, value);
    }

    /// The name at the start of a row and the value that ends at `end`.
    fn row(&mut self, area: Area, end: f32, name: &str, value: &str) {
        let y = area.center()[1];
        let value = self.shorten(area.width * 0.5, value);
        let value = value.as_str();
        let size = self.fit(LABEL, area.width * 0.5, value);
        self.text_right(area.x + end, y, size, MUTED, value);
        let taken = self.width(size, value).min(area.width * 0.5);
        let room = end - INSET - taken - if value.is_empty() { 0. } else { GAP };
        self.label_left(area.x + INSET, y, Color::WHITE, room, name);
    }

    /// A row that opens something, with an arrow. True when tapped.
    pub fn link_row(&mut self, area: Area, name: &str, value: &str) -> bool {
        self.surface(area, SURFACE);
        self.row(area, area.width - 75., name, value);
        let (x, y) = (area.x + area.width - 38., area.center()[1]);
        self.line(
            &[[x - 7., y - 12.], [x + 5., y], [x - 7., y + 12.]],
            4.,
            MUTED,
        );
        self.tapped(area)
    }

    /// One choice of a list, with a mark when `picked`. True when tapped.
    pub fn check_row(&mut self, area: Area, name: &str, picked: bool) -> bool {
        self.surface(area, SURFACE);
        self.row(area, area.width - 75., name, "");
        if picked {
            let (x, y) = (area.x + area.width - 45., area.center()[1]);
            self.line(
                &[[x - 14., y], [x - 4., y + 10.], [x + 14., y - 10.]],
                4.,
                Color::WHITE,
            );
        }
        self.tapped(area)
    }

    /// A name and a switch at the end of the row. True when it was turned.
    pub fn switch_row(&mut self, area: Area, name: &str, on: &mut bool) -> bool {
        let y = area.center()[1];
        let x = area.x + area.width - INSET - 108.;
        self.label_left(
            area.x + INSET,
            y,
            Color::WHITE,
            x - area.x - INSET - GAP,
            name,
        );
        self.toggle(x, y - 30., on)
    }

    /// Choices side by side on one tile, the chosen one filled. True when
    /// another one was tapped.
    pub fn segmented(&mut self, area: Area, labels: &[&str], chosen: &mut usize) -> bool {
        self.surface(area, SURFACE);
        let track = area.inset(6.);
        let width = track.width / labels.len().max(1) as f32;
        let mut changed = false;
        for i in 0..labels.len() {
            let choice = Area::new(track.x + width * i as f32, track.y, width, track.height);
            if self.tapped(choice) && *chosen != i {
                (*chosen, changed) = (i, true);
            }
        }
        for (i, text) in labels.iter().enumerate() {
            let choice = Area::new(track.x + width * i as f32, track.y, width, track.height);
            let mut ink = SEGMENT;
            if *chosen == i {
                let fill = (choice.x, choice.y, choice.width, choice.height);
                self.rect(fill.0, fill.1, fill.2, fill.3, RADIUS - 6., Color::WHITE);
                ink = BACKGROUND;
            }
            self.label(choice.center(), ink, width - 32., text);
        }
        changed
    }

    /// A question or a message over the whole page, with buttons at the
    /// bottom: the last one is the action. Returns the button that was tapped.
    /// Draw it instead of the page, not over it, so that nothing under it
    /// takes the tap.
    pub fn dialog<const N: usize>(
        &mut self,
        title: &str,
        body: &str,
        buttons: [(&str, Button); N],
    ) -> Option<usize> {
        let mut page = Area::page();
        let actions = page.take_bottom(ROW).columns::<N>();
        let middle = page.center()[1];
        let size = self.fit(42., 600., title);
        self.text(360., middle - 60., size, Color::WHITE, title);
        self.paragraph(360., middle + 30., 600., 28., SEGMENT, body);
        let mut tapped = None;
        for (i, ((text, style), area)) in buttons.into_iter().zip(actions).enumerate() {
            if self.action(area, style, text) {
                tapped = Some(i);
            }
        }
        tapped
    }

    /// Rows of [`ROW`] height in `area` that the finger scrolls. `offset` is
    /// kept by the add-on. `row` draws one; its controls take taps only while
    /// inside `area`.
    pub fn list(
        &mut self,
        area: Area,
        count: usize,
        offset: &mut f32,
        mut row: impl FnMut(&mut Self, usize, Area),
    ) {
        let pitch = ROW + GAP;
        let end = (pitch * count as f32 - GAP - area.height).max(0.);
        let [_, up] = self.drag(area.x, area.y, area.width, area.height);
        *offset = (*offset - up).clamp(0., end);
        self.clip(area.x, area.y, area.width, area.height);
        let first = (*offset / pitch) as usize;
        for i in first..count {
            let y = area.y + pitch * i as f32 - *offset;
            if y >= area.y + area.height {
                break;
            }
            row(self, i, Area::new(area.x, y, area.width, ROW));
        }
        self.unclip();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{canvas::Memory, wire::Touch};

    #[test]
    fn a_long_value_of_a_row_is_cut() {
        let mut memory = Memory::default();
        memory.metrics.body = vec![('a', 0.5), ('…', 0.5), ('n', 0.5)];
        let canvas = Canvas::new(0, Vec::new(), &mut memory);
        assert_eq!(canvas.shorten(48., "aaaa"), "aaaa");
        assert_eq!(canvas.shorten(48., "aaaaaaaa"), "aaa…");
    }

    #[test]
    fn a_page_is_cut_into_places() {
        let mut page = Area::page();
        let title = page.take_top(ROW);
        let buttons = page.take_bottom(ROW).columns::<2>();
        assert_eq!(title, Area::new(30., 120., 660., 80.));
        assert_eq!(page, Area::new(30., 220., 660., 370.));
        assert_eq!(buttons[1], Area::new(370., 610., 320., 80.));
    }

    #[test]
    fn a_list_scrolls_and_its_hidden_rows_take_no_tap() {
        let mut memory = Memory::default();
        let area = Area::new(0., 0., 100., 180.);
        let mut offset = 0.;
        let touches = vec![
            Touch::Down(50., 150.),
            Touch::Move(50., 20.),
            Touch::Up(50., 20.),
        ];
        let mut canvas = Canvas::new(0, touches, &mut memory);
        canvas.list(area, 5, &mut offset, |_, _, _| {});
        assert_eq!(offset, 130.);
        let touches = vec![Touch::Down(50., 190.), Touch::Up(50., 190.)];
        let mut canvas = Canvas::new(1, touches, &mut memory);
        canvas.list(area, 5, &mut offset, |canvas, _, row| {
            assert!(!canvas.tapped(row), "below the list");
        });
    }

    #[test]
    fn a_tap_picks_a_segment() {
        let mut memory = Memory::default();
        let touches = vec![Touch::Down(150., 10.), Touch::Up(150., 10.)];
        let mut chosen = 0;
        let mut canvas = Canvas::new(0, touches, &mut memory);
        assert!(canvas.segmented(Area::new(0., 0., 212., 80.), &["a", "b"], &mut chosen));
        assert_eq!(chosen, 1);
    }
}
