//! Two mutually exclusive choices on one settings tile. The editor can
//! show two of these simultaneously, each with its own moving selection.
use super::{layers::PANEL_BACKGROUND, App, Egui, SIDE};
use crate::input::geometry::Point;
use crate::{
    locale::{Key, Locale},
    settings, Pixel,
};
use air_ui::widget::Segmented;
use egui::{vec2, Painter, Rect};

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Segments {
    Power,
    History,
    Sign,
    Amount,
    Occurrence,
    Forecast,
}

impl Segments {
    pub fn bounds(self) -> Rect {
        match self {
            Self::Power | Self::Sign | Self::Occurrence => settings::row(0),
            Self::Amount => settings::row(1),
            Self::History | Self::Forecast => settings::row(5),
        }
    }

    pub fn pick(self, start: Point, end: Point) -> Option<bool> {
        Segmented::pick(self.bounds(), start, end)
    }

    fn labels(self) -> [Key; 2] {
        match self {
            Self::Power => [Key::PluggedIn, Key::OnBattery],
            Self::History => [Key::DayRange, Key::MonthRange],
            Self::Forecast => [Key::DayRange, Key::ForecastDays],
            Self::Sign => [Key::OffsetAdd, Key::OffsetSubtract],
            Self::Amount => [Key::OffsetValue, Key::OffsetPercent],
            Self::Occurrence => [Key::BeforeChange, Key::AfterChange],
        }
    }
}

/// Two prepared looks of a switch tile: the bare track with grey labels,
/// and the selection colour over the whole track with white labels. A
/// moving selection is a window from the second one over the first.
pub(super) struct Strips {
    pair: Segments,
    locale: Locale,
    off: Vec<Pixel>,
    on: Vec<Pixel>,
}

impl Egui {
    /// Draws a switch with a moving selection by copying prepared rows.
    pub(super) fn draw_segments(
        &mut self,
        app: &App,
        frame: &mut [Pixel],
        pair: Segments,
        right: bool,
    ) {
        let locale = app.screen.prefs.locale;
        let bounds = pair.bounds();
        let (top, rows) = (bounds.top() as usize, bounds.height() as usize);
        if !self
            .segment_strips
            .as_ref()
            .is_some_and(|s| s.pair == pair && s.locale == locale)
        {
            let [off, on] = [false, true].map(|on| {
                let mut pixels = vec![PANEL_BACKGROUND; rows * SIDE];
                self.raster_strip(&mut pixels, |ui, p| {
                    ui.segment_look(app, p, pair, on, -bounds.top())
                });
                pixels
            });
            self.segment_strips = Some(Strips {
                pair,
                locale,
                off,
                on,
            });
        }
        let strips = self.segment_strips.as_ref().unwrap();
        let area = &mut frame[top * SIDE..(top + rows) * SIDE];
        let progress = app.navigation.motion.segment_position(pair, right);
        self.segmented(app, pair, 0.)
            .compose::<SIDE>(area, &strips.off, &strips.on, progress);
    }

    /// The tile of `pair` in the current language, moved down by `dy`.
    fn segmented(&self, app: &App, pair: Segments, dy: f32) -> Segmented<'static> {
        let locale = app.screen.prefs.locale;
        Segmented {
            bounds: pair.bounds().translate(vec2(0., dy)),
            labels: pair.labels().map(|k| locale.text(k)),
        }
    }

    fn segment_look(&self, app: &App, p: &Painter, pair: Segments, on: bool, dy: f32) {
        self.segmented(app, pair, dy).paint_look(p, on);
    }

    pub(super) fn segments(&self, app: &App, p: &Painter, pair: Segments, right: bool, dy: f32) {
        let progress = app.navigation.motion.segment_position(pair, right);
        self.segmented(app, pair, dy).paint(p, progress);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::geometry::point;
    use crate::ui::ACCENT;
    use crate::Preview;
    use crate::{history::Window, locale::Locale, nav::Page, offset, touch::Pointer, SIDE};
    use egui::{pos2, Color32};
    use std::time::Duration;

    fn tap(ui: &mut Preview, x: f32, y: f32, ms: u64) {
        let p = pos2(x, y);
        ui.app
            .input_at(Pointer::Down(p.into()), Duration::from_millis(ms - 1));
        ui.app
            .input_at(Pointer::Up(p.into()), Duration::from_millis(ms));
    }

    #[test]
    fn both_halves_share_one_track_and_reverse_from_the_current_position() {
        let mut ui = Preview::new().unwrap();
        ui.app.navigation.page = Page::OffTimer(true);
        let mut pixels = vec![[0; 4]; SIDE * SIDE];
        let mut colors = |ui: &mut Preview| {
            ui.render(&mut pixels).unwrap();
            [32, 55, 330, 390, 665, 687].map(|x| {
                let [b, g, r, _] = pixels[160 * SIDE + x];
                Color32::from_rgb(r, g, b)
            })
        };
        let tile = settings::SURFACE;
        let chip = ACCENT;
        assert_eq!(colors(&mut ui), [tile, chip, chip, tile, tile, tile]);
        tap(&mut ui, 535., 160., 100);
        assert_eq!(ui.app.navigation.page, Page::OffTimer(false));
        ui.app.tick_ui(Duration::from_millis(190));
        assert_eq!(colors(&mut ui), [tile, tile, chip, chip, tile, tile]);
        let before = ui
            .app
            .navigation
            .motion
            .segment_position(Segments::Power, true);
        assert!((before - 0.5).abs() < 0.001);
        tap(&mut ui, 138., 160., 191);
        let after = ui
            .app
            .navigation
            .motion
            .segment_position(Segments::Power, false);
        assert!((before - after).abs() < 0.015);
        ui.app.tick_ui(Duration::from_millis(400));
        assert_eq!(colors(&mut ui), [tile, chip, chip, tile, tile, tile]);
        assert!(!ui.app.navigation.motion.animating());
        tap(&mut ui, 535., 160., 500);
        ui.app.tick_ui(Duration::from_millis(690));
        assert_eq!(colors(&mut ui), [tile, tile, tile, chip, chip, tile]);
        tap(&mut ui, 535., 160., 700);
        assert!(!ui.app.navigation.motion.animating());
    }

    #[test]
    fn separate_offset_choices_and_history_follow_their_own_taps() {
        let mut ui = Preview::new().unwrap();
        ui.app.navigation.page = Page::Offset(offset::View::Main);
        tap(&mut ui, 150., 360., 10);
        tap(&mut ui, 510., 160., 20);
        tap(&mut ui, 510., 260., 80);
        assert!(ui.app.editors.offset.negative && ui.app.editors.offset.percent);
        ui.app.tick_ui(Duration::from_millis(110));
        assert!(
            ui.app
                .navigation
                .motion
                .segment_position(Segments::Sign, true)
                > ui.app
                    .navigation
                    .motion
                    .segment_position(Segments::Amount, true)
        );
        tap(&mut ui, 60., 60., 125);
        // Leaving stops the choice motion; only the back slide runs.
        assert!(ui
            .app
            .navigation
            .motion
            .transition()
            .is_some_and(|(_, _, back)| back));
        ui.app.navigation.motion.now = Duration::from_millis(125 + 220);
        assert!(!ui.app.navigation.motion.animating());
        assert_eq!(ui.app.screen.prefs.offsets, offset::Offsets::default());
        ui.app.open_history(Window::Day);
        tap(&mut ui, 677., 656., 300);
        assert_eq!(ui.app.history.window, Window::Month);
        assert!(ui.app.navigation.motion.animating());
        ui.app.tick_ui(Duration::from_millis(500));
        assert!(!ui.app.navigation.motion.animating());
        tap(&mut ui, 47., 660., 600);
        assert_eq!(ui.app.history.window, Window::Day);
    }

    #[test]
    fn labels_and_touch_targets_stay_inside_their_own_half() {
        let mut ui = Preview::new().unwrap();
        let mut pixels = vec![[0; 4]; SIDE * SIDE];
        ui.render(&mut pixels).unwrap();
        for pair in [
            Segments::History,
            Segments::Power,
            Segments::Sign,
            Segments::Amount,
            Segments::Occurrence,
            Segments::Forecast,
        ] {
            let r = pair.bounds();
            let y = r.center().y;
            assert_eq!(pair.pick(point(359., y), point(361., y)), None);
            assert_eq!(pair.pick(point(24., y), point(31., y)), None);
            assert_eq!(pair.pick(point(640., y), point(643., y)), Some(true));
            for locale in Locale::ALL {
                for key in pair.labels() {
                    let text = locale.text(key);
                    let width = ui.egui.ctx.fonts_mut(|f| {
                        f.layout_no_wrap(
                            text.to_owned(),
                            egui::FontId::proportional(air_ui::text::LABEL),
                            Color32::WHITE,
                        )
                        .size()
                        .x
                    });
                    assert!(width <= 292., "{locale:?}: {text} ({width})");
                }
            }
        }
    }
}
