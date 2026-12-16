//! Manual display corrections, separate from the sensor's heat compensation and baseline.
//! Values are signed thousandths in KEYS order, in native units or relative percent.
#[cfg(feature = "reset-sim")]
pub(crate) mod demo;
pub(in crate::ui) mod sensor_reset;
mod view;
use crate::{
    locale::{Key, Locale},
    nav::{Navigation, Page},
    settings,
    ui::segments::Segments,
    units::{Units, VocUnit},
};
pub use air_offsets::Offsets;
use air_offsets::{Adjustment, MAX, TVOC};
use egui::{pos2, vec2, Pos2, Rect};
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Main,
    Edit,
    Keyboard,
    Reset,
    ResetCo2,
    ResetTvoc,
}

/// SnowApp stores sensor type IDs, not display positions. Only import these
/// when creating a profile. Zero or missing percent leaves the fixed amount.
pub(crate) fn from_vendor(ini: &str) -> Offsets {
    let mut fixed = Offsets::default();
    let mut relative = Offsets::default();
    let mut sensors = false;
    for line in ini.lines().map(str::trim) {
        if line.starts_with('[') {
            sensors = line == "[sensors]";
            continue;
        }
        if !sensors {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let Some((kind, id)) = key.trim().rsplit_once('_') else {
            continue;
        };
        let Some(i) = ["10", "15", "7", "5", "4"].iter().position(|v| *v == id) else {
            continue;
        };
        let percent = match kind {
            "percentage_offset" => true,
            "value_offset" => false,
            _ => continue,
        };
        let Ok(value) = value.trim().parse::<f64>() else {
            continue;
        };
        if !value.is_finite() {
            continue;
        }
        let a = Adjustment {
            milli: (value * 1000.).round() as i32,
            percent,
        };
        if a.valid(i) {
            let target = if percent { &mut relative } else { &mut fixed };
            target.0[i] = a;
        }
    }
    for (i, a) in relative.0.into_iter().enumerate() {
        if a.milli != 0 {
            fixed.0[i] = a
        }
    }
    fixed
}

fn can_choose_amount_type(i: usize) -> bool {
    matches!(i, 0 | 2 | 3)
}

fn compact(n: f64) -> String {
    format!("{n:.3}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .into()
}

// These are differences, not measurements. In particular there is no 32°F
// intercept, and zero tVOC stays zero rather than the 0.005 mg/m³ minimum.
fn scale(i: usize, units: Units) -> f64 {
    match i {
        1 => match units.tvoc {
            VocUnit::MgM3 => 1. / 218.77,
            VocUnit::Ppb => 1.,
            VocUnit::Ppm => 0.001,
        },
        4 if units.fahrenheit => 1.8,
        _ => 1.,
    }
}

// A legacy adjustment is stored in thousandths of a ppb. Below one
// keyboard step in the selected unit, keep the exact native value visible.
fn edit_units(sensor: usize, a: Adjustment, mut units: Units) -> Units {
    if sensor == TVOC
        && !a.percent
        && a.milli != 0
        && f64::from(a.milli.unsigned_abs()) * scale(sensor, units) < 1.
    {
        units.tvoc = VocUnit::Ppb;
    }
    units
}

trait Magnitude {
    fn magnitude(self, i: usize, units: Units) -> String;
}
impl Magnitude for Adjustment {
    fn magnitude(self, i: usize, units: Units) -> String {
        let n = f64::from(self.milli.unsigned_abs()) / 1000.;
        if self.percent {
            compact(n)
        } else if i == 1 && units.tvoc == VocUnit::MgM3 && n == 2187. {
            "9.999".into()
        } else {
            compact(n * scale(i, units))
        }
    }
}

trait Describe {
    fn describe(&self, i: usize, units: Units, locale: Locale) -> String;
}
impl Describe for Offsets {
    fn describe(&self, i: usize, units: Units, locale: Locale) -> String {
        let a = self.0[i];
        if a.milli == 0 {
            return String::new();
        }
        let sign = if a.milli < 0 { "−" } else { "+" };
        let units = edit_units(i, a, units);
        let suffix = offset_unit(i, a.percent, units, locale);
        format!("{sign}{} {suffix}", a.magnitude(i, units))
    }
}

fn offset_unit(sensor: usize, percent: bool, units: Units, locale: Locale) -> &'static str {
    if percent {
        "%"
    } else if sensor == 3 {
        locale.text(Key::PercentagePoints)
    } else {
        units.localized_label(sensor, locale)
    }
}

pub(crate) const KEYS: [&str; 12] = ["1", "2", "3", "4", "5", "6", "7", "8", "9", ".", "0", ""];
pub(crate) fn key_rect(k: usize) -> Rect {
    let x = 30. + (k % 3) as f32 * (668. / 3.);
    let y = 345. + (k / 3) as f32 * (353. / 4.);
    Rect::from_min_size(pos2(x.round(), y.round()), vec2(215., 80.))
}

#[derive(Default)]
pub struct Editor {
    units: Units,
    pub(crate) sensor: usize,
    pub(crate) negative: bool,
    pub(crate) percent: bool,
    pub(crate) text: String,
    pub(crate) error: bool,
    pressed: Option<usize>,
    slide: Option<(Duration, bool)>,
    shake: Option<Duration>,
}

impl Editor {
    fn new(sensor: usize, current: Adjustment, units: Units) -> Self {
        let units = edit_units(sensor, current, units);
        Self {
            units,
            sensor,
            negative: current.milli < 0,
            // Keep a saved fixed ppb adjustment until explicitly cleared.
            percent: current.percent || (sensor == TVOC && current.milli == 0),
            text: current.magnitude(sensor, units),
            ..Default::default()
        }
    }

    pub(crate) fn single(&self) -> bool {
        !can_choose_amount_type(self.sensor)
    }
    fn input_rect(&self) -> Rect {
        settings::row(if self.single() { 1 } else { 2 })
    }

    pub(crate) fn unit(&self, locale: Locale) -> &'static str {
        offset_unit(self.sensor, self.percent, self.units, locale)
    }
    pub(crate) fn limit(&self) -> f64 {
        let units = self.units;
        if self.percent {
            100.
        } else if self.sensor == 1 && units.tvoc == VocUnit::MgM3 {
            9.999
        } else {
            f64::from(MAX[self.sensor]) * scale(self.sensor, units)
        }
    }
    pub(crate) fn hint(&self, locale: Locale) -> String {
        locale
            .text(Key::OffsetRange)
            .replace("{max}", &compact(self.limit()))
            .replace("{unit}", self.unit(locale))
    }
    fn adjustment(&self, prior: Adjustment) -> Option<Adjustment> {
        let units = self.units;
        let n = self.text.parse::<f64>().ok()?;
        if !prior.valid(self.sensor) || !(0.0..=self.limit()).contains(&n) {
            return None;
        }
        let mut milli =
            if prior.percent == self.percent && self.text == prior.magnitude(self.sensor, units) {
                // Merely opening and confirming after a change of units must not re-round.
                prior.milli.abs()
            } else if self.percent {
                (1000. * n).round() as i32
            } else {
                // The last few thousandths of mg/m³ map to the saturated 2187 ppb.
                let raw = n / scale(self.sensor, units);
                (1000. * raw.min(f64::from(MAX[self.sensor]))).round() as i32
            };
        if self.negative {
            milli = -milli
        }
        let out = Adjustment {
            milli,
            percent: self.percent && milli != 0,
        };
        out.valid(self.sensor).then_some(out)
    }

    fn hit(start: Pos2, end: Pos2) -> Option<usize> {
        (0..KEYS.len()).find(|&k| {
            let rect = key_rect(k);
            rect.contains(start) && rect.contains(end)
        })
    }

    pub(crate) fn preview(&mut self, contact: Option<(Pos2, Pos2)>) -> bool {
        let next = contact.and_then(|(start, end)| Self::hit(start, end));
        std::mem::replace(&mut self.pressed, next) != next
    }

    fn key(&mut self, k: usize) {
        let s = &mut self.text;
        if k == 11 {
            s.pop();
            if s.is_empty() {
                s.push('0')
            }
        } else if k == 9 {
            if s.contains('.') {
                return;
            }
            s.push('.');
        } else {
            if s.split_once('.').is_some_and(|(_, frac)| frac.len() >= 3) || s.len() >= 8 {
                return;
            }
            if s == "0" {
                s.clear()
            }
            s.push_str(KEYS[k]);
        }
        self.error = false;
        self.shake = None;
    }

    fn transition(&mut self, now: Duration, open: bool) {
        self.slide = (!now.is_zero()).then_some((now, open));
    }

    /// QStackView.setAnimation2Vertical, OutCubic over 300 ms.
    pub(crate) fn progress(&self, now: Duration, keyboard: bool) -> f32 {
        if let Some((at, open)) = self.slide {
            let t = (now.saturating_sub(at).as_secs_f32() / 0.3).min(1.);
            let remaining = (1. - t).powi(3);
            if open {
                1. - remaining
            } else {
                remaining
            }
        } else {
            f32::from(keyboard)
        }
    }

    pub(crate) fn sliding(&self, now: Duration) -> bool {
        self.slide.is_some_and(|(_, open)| {
            let y = (720. * self.progress(now, open)).round();
            y != if open { 720. } else { 0. }
        })
    }

    pub(crate) fn shake(&self, now: Duration) -> f32 {
        let Some(at) = self.shake else { return 0. };
        let elapsed = now.saturating_sub(at).as_secs_f32();
        if elapsed >= 0.2 {
            return 0.;
        }
        let t = (elapsed * 10.).fract();
        let q = if t < 0.5 {
            2. * t * t
        } else {
            1. - 2. * (1. - t).powi(2)
        };
        -9. + 18. * q
    }

    pub fn tick(&mut self, now: Duration) -> bool {
        let redraw = self.slide.is_some() || self.shake.is_some();
        if self
            .slide
            .is_some_and(|(at, _)| now.saturating_sub(at) >= Duration::from_millis(300))
        {
            self.slide = None
        }
        if self
            .shake
            .is_some_and(|at| now.saturating_sub(at) >= Duration::from_millis(200))
        {
            self.shake = None
        }
        redraw
    }
}

impl Navigation {
    pub(crate) fn offset_input(&mut self, view: View, start: Pos2, end: Pos2) -> bool {
        let hit = |r: Rect| r.contains(start) && r.contains(end);
        let tap = |x, y, w, h| hit(Rect::from_min_size(pos2(x, y), vec2(w, h)));
        let back = tap(0., 0., 120., 120.);
        #[cfg(feature = "reset-sim")]
        if let Some(session) = &mut self.reset_demo {
            if let Some(handled) = session.input(view, start, end) {
                return handled;
            }
        }
        let e = &mut self.offset;
        let prefs = &mut self.screen.prefs;
        let now = self.motion.now;
        let units = prefs.units;
        if back && view != View::Keyboard {
            self.page = match view {
                View::Main | View::Reset => Page::Menu,
                View::ResetCo2 | View::ResetTvoc => Page::Offset(View::Reset),
                _ => Page::Offset(View::Main),
            };
            *e = Editor::default();
            return true;
        }
        match view {
            View::Main => {
                let Some(i) = (0..crate::KEYS.len()).find(|&i| settings::hit(i, start, end)) else {
                    return false;
                };
                *e = Editor::new(i, prefs.offsets.0[i], units);
                self.page = Page::Offset(View::Edit);
            }
            View::Edit => {
                let current = &mut prefs.offsets.0[e.sensor];
                if tap(600., 0., 120., 120.) {
                    let Some(next) = e.adjustment(*current) else {
                        return false;
                    };
                    *current = next;
                    self.page = Page::Offset(View::Main);
                } else if current.milli != 0 && tap(540., 30., 60., 60.) {
                    *current = Adjustment::default();
                    self.page = Page::Offset(View::Main);
                } else if hit(e.input_rect()) {
                    e.transition(now, true);
                    self.page = Page::Offset(View::Keyboard);
                } else if let Some(negative) = Segments::Sign.pick(start, end) {
                    if e.negative != negative {
                        self.motion.select_segment(Segments::Sign, negative);
                        e.negative = negative;
                    }
                } else if !e.single() {
                    let Some(percent) = Segments::Amount.pick(start, end) else {
                        return false;
                    };
                    if e.percent != percent {
                        self.motion.select_segment(Segments::Amount, percent);
                        e.percent = percent;
                        e.text = "0".into();
                    }
                } else {
                    return false;
                }
            }
            View::Keyboard if back => {
                if e.adjustment(prefs.offsets.0[e.sensor]).is_some() {
                    self.page = Page::Offset(View::Edit);
                    e.transition(now, false);
                } else {
                    e.error = true;
                    e.shake = Some(now);
                }
            }
            View::Keyboard => {
                let Some(k) = Editor::hit(start, end) else {
                    return false;
                };
                e.key(k);
            }
            View::Reset if settings::hit(0, start, end) => {
                self.page = Page::Offset(View::ResetTvoc)
            }
            View::Reset if settings::hit(1, start, end) => self.page = Page::Offset(View::ResetCo2),
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn import_uses_sensor_ids_and_percentage_priority_only_in_sensors_section() {
        let p = crate::screen::Preferences::from_vendor(
            "[sensors]
percentage_offset_7=-10
value_offset_7=80
value_offset_4=-1.5
percentage_offset_4=20
value_offset_5=5
percentage_offset_5=0
percentage_offset_15=10
value_offset_10=-2
percentage_offset_10=101
value_offset_5=NaN
[other]
percentage_offset_15=-90",
        );
        assert!(p.valid());
        for (i, raw, expected) in [
            (0, 13., 11.),
            (1, 250., 275.),
            (2, 700., 630.),
            (3, 55., 60.),
            (4, 23.5, 22.),
        ] {
            assert_eq!(p.offsets.apply(i, raw), expected);
        }
    }

    #[test]
    fn localized_humidity_hints_distinguish_points_and_percent() {
        let units = Units::default();
        let mut offsets = Offsets::default();
        offsets.0[3].milli = 1500;
        let mut editor = Editor::new(3, offsets.0[3], units);
        assert_eq!(offsets.describe(3, units, Locale::Ru), "+1.5 п. п.");
        assert_eq!(offsets.describe(3, units, Locale::De), "+1.5 Prozentpunkte");
        assert_eq!(editor.hint(Locale::En), "0 to 100 pp");
        editor.percent = true;
        assert_eq!(editor.hint(Locale::En), "0 to 100 %");
        for locale in Locale::ALL {
            assert!(!editor.hint(locale).contains('{'));
        }
    }

    fn tap(nav: &mut Navigation, x: f32, y: f32) -> bool {
        let Page::Offset(view) = nav.page else {
            panic!()
        };
        nav.offset_input(view, pos2(x, y), pos2(x, y))
    }

    fn key(nav: &mut Navigation, k: usize) {
        let center = key_rect(k).center();
        assert!(tap(nav, center.x, center.y));
    }

    #[test]
    fn corrections_are_exclusive_and_clamped_in_native_units() {
        let mut offsets = Offsets::default();
        for (sensor, milli, percent, input, expected) in [
            (0, -11_000, false, 3., 0.),
            (1, 100_000, false, 2150., 2187.),
            (2, -70_000, true, 550., 400.),
            (2, 50_000, true, 600., 900.),
            (2, 500_000, false, 9900., 9999.),
            (3, 10_000, false, 50., 60.),
            (3, 10_000, true, 50., 55.),
            (3, 100_000, true, 76., 100.),
            (4, -1500, false, 24., 22.5),
            (4, -50_000, false, 0., -20.),
        ] {
            offsets.0[sensor] = Adjustment { milli, percent };
            assert!(offsets.valid());
            assert_eq!(offsets.apply(sensor, input), expected);
            assert_eq!(offsets.apply(sensor, 99999.), 99999.);
            assert!(offsets.apply(sensor, f64::NAN).is_nan());
        }
        let json = serde_json::to_string(&offsets).unwrap();
        assert_eq!(serde_json::from_str::<Offsets>(&json).unwrap(), offsets);
    }

    #[test]
    fn invalid_preferences_fail_closed() {
        for (i, milli, percent) in [
            (0, 1_000_000, false),
            (1, 100_001, true),
            (2, 100_001, true),
            (3, i32::MIN, false),
            (4, 1, true),
        ] {
            let mut offsets = Offsets::default();
            offsets.0[i] = Adjustment { milli, percent };
            assert!(!offsets.valid());
            assert_eq!(offsets.apply(i, 600.), 600.);
        }
    }

    #[test]
    fn delta_conversion_has_no_fahrenheit_intercept_or_mg_floor() {
        let mut units = Units {
            fahrenheit: true,
            tvoc: VocUnit::MgM3,
            ..Units::default()
        };
        let none = Adjustment::default();
        let mut e = Editor::new(4, none, units);
        assert!(e.single());
        e.text = "1.8".into();
        e.negative = true;
        let temp = e.adjustment(none).unwrap();
        assert_eq!(temp.milli, -1000);
        assert_eq!(temp.magnitude(4, Units::default()), "1");
        e.text = "108.001".into();
        assert!(e.adjustment(none).is_none());
        assert_eq!(none.magnitude(TVOC, units), "0");
        e = Editor::new(
            TVOC,
            Adjustment {
                milli: 5000,
                percent: false,
            },
            units,
        );
        assert!(!e.percent);
        e.text = "1".into();
        let voc = e.adjustment(none).unwrap();
        assert_eq!(voc.milli, 218_770);
        e.text = "9.999".into();
        assert_eq!(e.adjustment(none).unwrap().milli, 2_187_000);
        e.text = "10".into();
        assert!(e.adjustment(none).is_none());
        units.tvoc = VocUnit::Ppm;
        e = Editor::new(1, voc, units);
        assert_eq!(e.text, "0.219");
        assert_eq!(e.adjustment(voc), Some(voc));
        e.text = "2.188".into();
        assert!(e.adjustment(voc).is_none());
    }

    #[test]
    fn small_fixed_tvoc_offset_is_visible_and_can_be_cleared_by_typing_zero() {
        for tvoc in [VocUnit::Ppm, VocUnit::MgM3] {
            let mut nav = Navigation::co2();
            nav.page = Page::Offset(View::Main);
            nav.screen.prefs.units.tvoc = tvoc;
            let old = Adjustment {
                milli: -75,
                percent: false,
            };
            nav.screen.prefs.offsets.0[TVOC] = old;
            let prefs = nav.screen.prefs;
            assert_eq!(
                prefs.offsets.describe(TVOC, prefs.units, Locale::En),
                "−0.075 ppb"
            );
            let row = settings::row(TVOC).center();
            assert!(tap(&mut nav, row.x, row.y));
            assert_eq!(nav.offset.text, "0.075");
            assert_eq!(nav.offset.unit(Locale::En), "ppb");
            assert_eq!(nav.offset.hint(Locale::En), "0 to 2187 ppb");
            assert!(tap(&mut nav, 660., 60.));
            assert_eq!(nav.screen.prefs, prefs);
            assert!(tap(&mut nav, row.x, row.y));
            assert!(tap(&mut nav, 300., 260.));
            for _ in 0..4 {
                key(&mut nav, 11);
            }
            assert_eq!(nav.offset.text, "0");
            assert!(tap(&mut nav, 60., 60.));
            assert_eq!(nav.screen.prefs, prefs);
            assert!(tap(&mut nav, 660., 60.));
            assert_eq!(nav.screen.prefs.offsets.0[TVOC], Adjustment::default());
            assert_eq!(nav.screen.prefs.units.tvoc, tvoc);
            assert!(tap(&mut nav, row.x, row.y));
            assert!(nav.offset.percent);
        }
    }

    #[test]
    fn legacy_tvoc_editor_keeps_its_unit_through_cancel_sign_and_profile_reload() {
        for (tvoc, milli, label, unit) in [
            (VocUnit::Ppb, 1, "0.001", "ppb"),
            (VocUnit::Ppm, 999, "0.999", "ppb"),
            (VocUnit::Ppm, 1000, "0.001", "ppm"),
            (VocUnit::MgM3, 218, "0.218", "ppb"),
            (VocUnit::MgM3, 219, "0.001", "mg/m³"),
        ] {
            let mut nav = Navigation::co2();
            nav.page = Page::Offset(View::Main);
            nav.screen.prefs.units.tvoc = tvoc;
            nav.screen.prefs.offsets.0[TVOC].milli = milli;
            let initial = nav.screen.prefs;
            let row = settings::row(TVOC).center();
            assert!(tap(&mut nav, row.x, row.y));
            assert_eq!(nav.offset.text, label);
            assert_eq!(nav.offset.unit(Locale::En), unit);
            assert!(tap(&mut nav, 300., 260.));
            key(&mut nav, 11);
            assert_eq!(nav.offset.unit(Locale::En), unit);
            assert!(tap(&mut nav, 60., 60.));
            assert!(tap(&mut nav, 60., 60.));
            assert_eq!(nav.screen.prefs, initial);
            assert!(tap(&mut nav, row.x, row.y));
            assert!(tap(&mut nav, 480., 160.));
            assert!(tap(&mut nav, 660., 60.));
            let stored = serde_json::to_vec(&nav.screen.prefs).unwrap();
            let saved: crate::screen::Preferences = serde_json::from_slice(&stored).unwrap();
            assert_eq!(saved.offsets.0[TVOC].milli, -milli);
            assert_eq!(saved.units.tvoc, tvoc);
            assert_eq!(
                saved.offsets.describe(TVOC, saved.units, Locale::En),
                format!("−{label} {unit}")
            );
        }
    }

    #[test]
    fn tvoc_uses_percent_after_clearing_a_legacy_absolute_offset() {
        let mut nav = Navigation::co2();
        nav.page = Page::Offset(View::Main);
        nav.screen.prefs.units.tvoc = VocUnit::Ppm;
        let old = Adjustment {
            milli: -20_000,
            percent: false,
        };
        nav.screen.prefs.offsets.0[TVOC] = old;
        let row = settings::row(TVOC).center();
        assert!(tap(&mut nav, row.x, row.y));
        assert_eq!(nav.offset.text, "0.02");
        assert!(!nav.offset.percent);
        assert!(tap(&mut nav, 660., 60.));
        assert_eq!(nav.screen.prefs.offsets.0[TVOC], old);
        assert!(tap(&mut nav, row.x, row.y));
        assert!(tap(&mut nav, 570., 60.));
        assert!(tap(&mut nav, row.x, row.y));
        assert!(nav.offset.single() && nav.offset.percent);
        assert_eq!(nav.offset.unit(Locale::En), "%");
        assert!(tap(&mut nav, 480., 185.));
        assert!(tap(&mut nav, 480., 260.));
        for k in [0, 10, 0] {
            key(&mut nav, k);
        }
        assert!(tap(&mut nav, 60., 60.));
        assert!(nav.offset.error);
        key(&mut nav, 11);
        assert!(tap(&mut nav, 60., 60.));
        assert!(tap(&mut nav, 660., 60.));
        assert_eq!(nav.screen.prefs.offsets.apply(TVOC, 250.), 225.);
        assert!(tap(&mut nav, row.x, row.y));
        assert!(nav.offset.negative && nav.offset.percent);
        assert_eq!(nav.offset.text, "10");
    }

    #[test]
    fn touch_during_slide_cannot_type_or_save_on_release() {
        use crate::touch::Pointer;
        let mut n = Navigation::co2();
        n.page = Page::Offset(View::Main);
        let row = settings::row(2).center();
        assert!(tap(&mut n, row.x, row.y));
        let ms = Duration::from_millis;
        let touch = |n: &mut Navigation, p, down, up| {
            n.input_at(Pointer::Down(p), ms(down));
            n.input_at(Pointer::Up(p), ms(up));
        };
        touch(&mut n, row, 1, 15);
        assert_eq!(n.page, Page::Offset(View::Keyboard));
        let key = key_rect(0).center();
        touch(&mut n, key, 40, 350);
        assert_eq!(n.offset.text, "0");
        touch(&mut n, key, 351, 390);
        assert_eq!(n.offset.text, "1");
        touch(&mut n, pos2(60., 60.), 410, 440);
        assert_eq!(n.page, Page::Offset(View::Edit));
        touch(&mut n, pos2(660., 60.), 455, 820);
        assert_eq!(n.page, Page::Offset(View::Edit));
        assert_eq!(n.screen.prefs.offsets, Offsets::default());
    }

    #[test]
    fn numeric_keyboard_confirms_to_draft_then_saves_or_discards() {
        let mut nav = Navigation::co2();
        nav.page = Page::Offset(View::Main);
        let co2 = settings::row(2).center();
        assert!(!tap(&mut nav, co2.x, settings::top(2) - settings::GAP / 2.));
        assert!(tap(&mut nav, co2.x, co2.y));
        assert!(tap(&mut nav, 480., 185.));
        assert!(tap(&mut nav, 480., 260.));
        assert!(tap(&mut nav, 480., 360.));
        for k in [0, 10, 0] {
            key(&mut nav, k)
        }
        assert_eq!(nav.offset.text, "101");
        assert!(tap(&mut nav, 60., 60.));
        assert!(nav.offset.error);
        assert_eq!(nav.page, Page::Offset(View::Keyboard));
        key(&mut nav, 11);
        assert!(!nav.offset.error);
        assert!(tap(&mut nav, 60., 60.));
        assert_eq!(nav.page, Page::Offset(View::Edit));
        assert_eq!(nav.screen.prefs.offsets, Offsets::default());
        assert!(tap(&mut nav, 660., 60.));
        assert_eq!(nav.screen.prefs.offsets.apply(2, 700.), 630.);
        assert!(tap(&mut nav, co2.x, co2.y));
        assert!(tap(&mut nav, 160., 185.));
        assert!(tap(&mut nav, 60., 60.));
        assert_eq!(nav.screen.prefs.offsets.apply(2, 700.), 630.);
        assert!(tap(&mut nav, co2.x, co2.y));
        assert!(tap(&mut nav, 570., 60.));
        assert_eq!(nav.screen.prefs.offsets, Offsets::default());
    }

    #[test]
    fn vertical_slide_and_invalid_hint_stop_requesting_frames() {
        let mut e = Editor::default();
        let t = Duration::from_secs(5);
        e.transition(t, true);
        assert_eq!(e.progress(t, true), 0.);
        assert_eq!(e.progress(t + Duration::from_millis(150), true), 0.875);
        assert!(e.tick(t + Duration::from_millis(300)));
        assert_eq!(e.progress(t + Duration::from_millis(300), true), 1.);
        assert!(!e.tick(t + Duration::from_millis(310)));
        e.transition(t, false);
        assert_eq!(e.progress(t + Duration::from_millis(150), false), 0.125);
        e.tick(t + Duration::from_millis(300));
        e.shake = Some(t);
        assert_eq!(e.shake(t), -9.);
        assert!(e.tick(t + Duration::from_millis(200)));
        assert!(!e.tick(t + Duration::from_millis(210)));
    }

    #[test]
    fn reset_information_has_no_command_or_settings_side_effects() {
        let mut n = Navigation::co2();
        let prefs = n.screen.prefs;
        n.page = Page::Offset(View::Reset);
        for (y, view) in [(160., View::ResetTvoc), (260., View::ResetCo2)] {
            assert!(tap(&mut n, 320., y));
            assert_eq!(n.page, Page::Offset(view));
            assert!(!tap(&mut n, 360., 660.));
            assert_eq!(n.page, Page::Offset(view));
            assert_eq!(n.screen.prefs, prefs);
            assert!(tap(&mut n, 60., 60.));
        }
    }
}
