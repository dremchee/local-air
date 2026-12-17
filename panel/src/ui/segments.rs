//! Two mutually exclusive choices on one settings tile. The editor can
//! show two of these simultaneously, each with its own moving selection.
use super::{widgets, Egui};
use crate::{locale::Key, settings};
use egui::{pos2, vec2, Align2, Color32, Painter, Pos2, Rect};

#[derive(Clone, Copy)]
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

    pub fn pick(self, start: Pos2, end: Pos2) -> Option<bool> {
        let bounds = self.bounds();
        let right = |p: Pos2| p.x >= bounds.center().x;
        (bounds.contains(start) && bounds.contains(end) && right(start) == right(end))
            .then(|| right(end))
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

impl Egui {
    pub(super) fn segments(&self, p: &Painter, pair: Segments, right: bool, dy: f32) {
        const PAD: f32 = 6.;
        let bounds = pair.bounds().translate(vec2(0., dy));
        let track = bounds.shrink(PAD);
        let width = track.width() * 0.5;
        let progress = self.nav.motion.segment_position(pair, right);
        let selected = Rect::from_min_size(
            pos2(track.left() + (width * progress).round(), track.top()),
            vec2(width, track.height()),
        );
        p.rect_filled(bounds, settings::RADIUS, settings::TILE);
        p.rect_filled(selected, settings::RADIUS - PAD, widgets::BLUE);

        let locale = self.nav.screen.prefs.locale;
        let labels = pair.labels().map(|k| locale.text(k));
        let size = labels.iter().fold(30_f32, |size, label| {
            size.min(widgets::fit_font(p, label, 30., width - 32.).size)
        });
        for (i, label) in labels.into_iter().enumerate() {
            let x = track.left() + (i as f32 + 0.5) * width;
            let weight = if i == 0 { 1. - progress } else { progress };
            p.text(
                pos2(x, track.center().y - 1.),
                Align2::CENTER_CENTER,
                label,
                egui::FontId::proportional(size),
                Color32::from_gray((190. + 65. * weight).round() as u8),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{history::Window, locale::Locale, nav::Page, offset, touch::Pointer, SIDE};
    use std::time::Duration;

    fn tap(ui: &mut Egui, x: f32, y: f32, ms: u64) {
        let p = pos2(x, y);
        ui.nav
            .input_at(Pointer::Down(p), Duration::from_millis(ms - 1));
        ui.nav.input_at(Pointer::Up(p), Duration::from_millis(ms));
    }

    #[test]
    fn both_halves_share_one_track_and_reverse_from_the_current_position() {
        let mut ui = Egui::new().unwrap();
        ui.nav.page = Page::OffTimer(true);
        let mut pixels = vec![[0; 4]; SIDE * SIDE];
        let mut colors = |ui: &mut Egui| {
            ui.render(&mut pixels).unwrap();
            [32, 55, 330, 390, 665, 687].map(|x| {
                let [b, g, r, _] = pixels[160 * SIDE + x];
                Color32::from_rgb(r, g, b)
            })
        };
        let tile = settings::TILE;
        let chip = widgets::BLUE;
        assert_eq!(colors(&mut ui), [tile, chip, chip, tile, tile, tile]);
        tap(&mut ui, 535., 160., 100);
        assert_eq!(ui.nav.page, Page::OffTimer(false));
        ui.nav.tick_ui(Duration::from_millis(190));
        assert_eq!(colors(&mut ui), [tile, tile, chip, chip, tile, tile]);
        let before = ui.nav.motion.segment_position(Segments::Power, true);
        assert!((before - 0.5).abs() < 0.001);
        tap(&mut ui, 138., 160., 191);
        let after = ui.nav.motion.segment_position(Segments::Power, false);
        assert!((before - after).abs() < 0.015);
        ui.nav.tick_ui(Duration::from_millis(400));
        assert_eq!(colors(&mut ui), [tile, chip, chip, tile, tile, tile]);
        assert!(!ui.nav.motion.animating());
        tap(&mut ui, 535., 160., 500);
        ui.nav.tick_ui(Duration::from_millis(690));
        assert_eq!(colors(&mut ui), [tile, tile, tile, chip, chip, tile]);
        tap(&mut ui, 535., 160., 700);
        assert!(!ui.nav.motion.animating());
    }

    #[test]
    fn separate_offset_choices_and_history_follow_their_own_taps() {
        let mut ui = Egui::new().unwrap();
        ui.nav.page = Page::Offset(offset::View::Main);
        tap(&mut ui, 150., 360., 10);
        tap(&mut ui, 510., 160., 20);
        tap(&mut ui, 510., 260., 80);
        assert!(ui.nav.offset.negative && ui.nav.offset.percent);
        ui.nav.tick_ui(Duration::from_millis(110));
        assert!(
            ui.nav.motion.segment_position(Segments::Sign, true)
                > ui.nav.motion.segment_position(Segments::Amount, true)
        );
        tap(&mut ui, 60., 60., 125);
        // Leaving stops the choice motion; only the back slide runs.
        assert!(ui.nav.motion.transition().is_some_and(|(_, _, back)| back));
        ui.nav.motion.now = Duration::from_millis(125 + 220);
        assert!(!ui.nav.motion.animating());
        assert_eq!(ui.nav.screen.prefs.offsets, offset::Offsets::default());
        ui.nav.open_history(Window::Day);
        tap(&mut ui, 677., 656., 300);
        assert_eq!(ui.nav.window, Window::Month);
        assert!(ui.nav.motion.animating());
        ui.nav.tick_ui(Duration::from_millis(500));
        assert!(!ui.nav.motion.animating());
        tap(&mut ui, 47., 660., 600);
        assert_eq!(ui.nav.window, Window::Day);
    }

    #[test]
    fn labels_and_touch_targets_stay_inside_their_own_half() {
        let mut ui = Egui::new().unwrap();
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
            assert_eq!(pair.pick(pos2(359., y), pos2(361., y)), None);
            assert_eq!(pair.pick(pos2(24., y), pos2(31., y)), None);
            assert_eq!(pair.pick(pos2(640., y), pos2(643., y)), Some(true));
            for locale in Locale::ALL {
                for key in pair.labels() {
                    let text = locale.text(key);
                    let width = ui.ctx.fonts_mut(|f| {
                        f.layout_no_wrap(
                            text.to_owned(),
                            egui::FontId::proportional(30.),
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
