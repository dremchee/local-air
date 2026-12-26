//! Manual display corrections, separate from the sensor's heat compensation and baseline.
//! Values are signed thousandths in KEYS order, in native units or relative percent.
use crate::input::geometry::{Area, Point};
use crate::Sensor;
use crate::SENSORS;
pub(crate) mod calibration;
#[cfg(feature = "reset-sim")]
pub(crate) mod demo;
pub(crate) mod tvoc_reset;
use crate::{
    app::segments::Segments,
    app::App,
    locale::{Key, Locale},
    nav::Page,
    settings,
    units::{Units, VocUnit},
};
pub use air_offsets::Offsets;
use air_offsets::{Adjustment, MAX, TVOC};
use air_ui::widget::list::{Item, Line, List};
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    Sensors,
    Visible,
    #[default]
    Main,
    Edit,
    Keyboard,
    Reset,
    ResetCo2,
    ResetTvoc,
    /// The fresh-air warning before a CO2 calibration.
    Co2Confirm,
    /// The four-hour warning before a TVOC reset.
    TvocConfirm,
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

// TVOC keeps its stock percentage editor and temperature takes degrees.
fn can_choose_amount_type(i: usize) -> bool {
    matches!(SENSORS[i], Sensor::Pm25 | Sensor::Co2 | Sensor::Humidity)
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
    match SENSORS[i] {
        Sensor::Tvoc => match units.tvoc {
            VocUnit::MgM3 => 1. / air_sensors::tvoc::PPB_PER_MG_M3,
            VocUnit::Ppb => 1.,
            VocUnit::Ppm => 0.001,
        },
        Sensor::Temperature if units.fahrenheit => 1.8,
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
        } else if SENSORS[i] == Sensor::Tvoc
            && units.tvoc == VocUnit::MgM3
            && n == air_sensors::tvoc::PPB_MAX
        {
            compact(air_sensors::tvoc::MG_M3_MAX)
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
    } else if SENSORS[sensor] == Sensor::Humidity {
        locale.text(Key::PercentagePoints)
    } else {
        units.localized_label(SENSORS[sensor], locale)
    }
}

pub(crate) const KEYS: [&str; 12] = ["1", "2", "3", "4", "5", "6", "7", "8", "9", ".", "0", ""];
pub(crate) fn key_area(k: usize) -> Area {
    let x = 30. + (k % 3) as f32 * (668. / 3.);
    let y = 345. + (k / 3) as f32 * (353. / 4.);
    Area::new(x.round(), y.round(), 215., 80.)
}

#[derive(Default)]
pub struct Editor {
    units: Units,
    pub(crate) sensor: usize,
    pub(crate) negative: bool,
    pub(crate) percent: bool,
    pub(crate) text: String,
    pub(crate) error: bool,
    pub(crate) pressed: Option<usize>,
    slide: Option<(Duration, bool)>,
    shake: Option<Duration>,
    /// The station's latest CO2 calibration report, kept across edits.
    pub(crate) co2: Option<calibration::Service>,
    /// The TVOC reset run the station acted on, kept across edits.
    pub(crate) tvoc: Option<u64>,
    /// The TVOC startup page covers the reset button.
    pub(crate) tvoc_warming: bool,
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
    pub(crate) fn input_area(&self) -> Area {
        settings::row(if self.single() { 1 } else { 2 })
    }

    pub(crate) fn unit(&self, locale: Locale) -> &'static str {
        offset_unit(self.sensor, self.percent, self.units, locale)
    }
    pub(crate) fn limit(&self) -> f64 {
        let units = self.units;
        if self.percent {
            100.
        } else if SENSORS[self.sensor] == Sensor::Tvoc && units.tvoc == VocUnit::MgM3 {
            air_sensors::tvoc::MG_M3_MAX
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

    fn hit(start: Point, end: Point) -> Option<usize> {
        (0..KEYS.len()).find(|&k| {
            let key = key_area(k);
            start.inside(key) && end.inside(key)
        })
    }

    pub(crate) fn preview(&mut self, contact: Option<(Point, Point)>) -> bool {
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

/// Actions on sensor settings lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OffsetAction {
    Edit(usize),
    Open(Page),
    Toggle(usize),
}

impl App {
    /// Drawing and hit testing share the same rows, including disabled switches.
    pub(crate) fn offset_list(&self, view: View) -> Option<List<'static, OffsetAction>> {
        let prefs = &self.screen.prefs;
        let locale = prefs.locale;
        let link = |name: &'static str, value: String, action| {
            Item::new(Line::Link { name, value }, action)
        };
        let items = match view {
            View::Sensors => vec![
                link(
                    locale.text(Key::HomeSensors),
                    format!("{} / {}", prefs.visible_count(), SENSORS.len()),
                    OffsetAction::Open(Page::Offset(View::Visible)),
                ),
                link(
                    locale.text(Key::Offsets),
                    String::new(),
                    OffsetAction::Open(Page::Offset(View::Main)),
                ),
                link(
                    locale.text(Key::ResetSensors),
                    String::new(),
                    OffsetAction::Open(Page::Offset(View::Reset)),
                ),
                link(
                    locale.text(Key::Pm25Sensor),
                    String::new(),
                    OffsetAction::Open(Page::Pm25),
                ),
            ],
            View::Visible => SENSORS
                .into_iter()
                .enumerate()
                .map(|(i, sensor)| {
                    let on = !prefs.hidden_cards[i];
                    Item::new(
                        Line::Switch {
                            name: locale.text(crate::sensor::name(sensor)),
                            on,
                            available: !on || prefs.visible_count() > 1,
                        },
                        OffsetAction::Toggle(i),
                    )
                })
                .collect(),
            View::Main => crate::SENSORS
                .map(crate::sensor::name)
                .into_iter()
                .enumerate()
                .map(|(i, name)| {
                    link(
                        locale.text(name),
                        prefs.offsets.describe(i, prefs.units, locale),
                        OffsetAction::Edit(i),
                    )
                })
                .collect(),
            View::Reset => vec![
                link(
                    "tVOC",
                    String::new(),
                    OffsetAction::Open(Page::Offset(View::ResetTvoc)),
                ),
                link(
                    "CO",
                    String::new(),
                    OffsetAction::Open(Page::Offset(View::ResetCo2)),
                ),
            ],
            _ => return None,
        };
        Some(List::new(settings::LIST_ROWS, items))
    }
}

impl App {
    pub(crate) fn offset_back(&mut self, view: View) -> bool {
        #[cfg(feature = "reset-sim")]
        if self
            .sensors
            .reset_demo
            .as_ref()
            .is_some_and(|demo| demo.blocks_back(view))
        {
            return false;
        }
        let parent = match view {
            View::Co2Confirm | View::TvocConfirm => return false,
            View::Keyboard => {
                let e = &mut self.editors.offset;
                let now = self.navigation.motion.now;
                if e.adjustment(self.screen.prefs.offsets.0[e.sensor])
                    .is_some()
                {
                    self.navigation.page = Page::Offset(View::Edit);
                    e.transition(now, false);
                } else {
                    e.error = true;
                    e.shake = Some(now);
                }
                return true;
            }
            View::Sensors => Page::Menu,
            View::Visible | View::Main | View::Reset => Page::Offset(View::Sensors),
            View::ResetCo2 | View::ResetTvoc => Page::Offset(View::Reset),
            View::Edit => Page::Offset(View::Main),
        };
        self.editors.offset = Editor {
            co2: self.editors.offset.co2,
            tvoc: self.editors.offset.tvoc,
            tvoc_warming: self.editors.offset.tvoc_warming,
            ..Editor::default()
        };
        self.navigation.go_back(parent);
        true
    }

    pub(crate) fn offset_input(&mut self, view: View, start: Point, end: Point) -> bool {
        let hit = |r: Area| start.inside(r) && end.inside(r);
        let tap = |x, y, w, h| hit(Area::new(x, y, w, h));
        #[cfg(feature = "reset-sim")]
        if let Some(session) = &mut self.sensors.reset_demo {
            if let Some(handled) = session.input(view, start, end) {
                return handled;
            }
        }
        if let Some(handled) = self.co2_input(view, start, end) {
            return handled;
        }
        if let Some(handled) = self.tvoc_input(view, start, end) {
            return handled;
        }
        let e = &mut self.editors.offset;
        let prefs = &mut self.screen.prefs;
        let now = self.navigation.motion.now;
        let units = prefs.units;
        match view {
            View::Sensors | View::Visible | View::Main | View::Reset => {
                let action = self
                    .offset_list(view)
                    .and_then(|l| l.tap(start, end).copied());
                match action {
                    Some(OffsetAction::Edit(i)) => {
                        let prefs = &self.screen.prefs;
                        self.editors.offset = Editor::new(i, prefs.offsets.0[i], units);
                        self.navigation.page = Page::Offset(View::Edit);
                    }
                    Some(OffsetAction::Toggle(i)) => {
                        let prefs = &mut self.screen.prefs;
                        prefs.hidden_cards[i] = !prefs.hidden_cards[i];
                        if prefs.hidden_cards[self.navigation.selected] {
                            // The last visible switch is disabled in the shared list.
                            self.navigation.selected = prefs
                                .hidden_cards
                                .iter()
                                .position(|&hidden| !hidden)
                                .unwrap();
                        }
                        prefs.card = self.navigation.selected;
                        self.navigation
                            .motion
                            .switched(settings::row(i).center().y, !prefs.hidden_cards[i]);
                    }
                    Some(OffsetAction::Open(next)) => self.navigation.page = next,
                    None => return false,
                }
            }
            View::Edit => {
                let current = &mut prefs.offsets.0[e.sensor];
                if tap(600., 0., 120., 120.) {
                    let Some(next) = e.adjustment(*current) else {
                        return false;
                    };
                    *current = next;
                    self.navigation.step_back(Page::Offset(View::Main));
                } else if current.milli != 0 && tap(540., 30., 60., 60.) {
                    *current = Adjustment::default();
                    self.navigation.step_back(Page::Offset(View::Main));
                } else if hit(e.input_area()) {
                    e.transition(now, true);
                    self.navigation.page = Page::Offset(View::Keyboard);
                } else if let Some(negative) = Segments::Sign.pick(start, end) {
                    if e.negative != negative {
                        self.navigation
                            .motion
                            .select_segment(Segments::Sign, negative);
                        e.negative = negative;
                    }
                } else if !e.single() {
                    let Some(percent) = Segments::Amount.pick(start, end) else {
                        return false;
                    };
                    if e.percent != percent {
                        self.navigation
                            .motion
                            .select_segment(Segments::Amount, percent);
                        e.percent = percent;
                        e.text = "0".into();
                    }
                } else {
                    return false;
                }
            }
            View::Keyboard => {
                let Some(k) = Editor::hit(start, end) else {
                    return false;
                };
                e.key(k);
                self.navigation.motion.key_tapped(end);
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests;
