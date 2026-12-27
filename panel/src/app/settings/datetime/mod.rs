//! Offline CGS1 clock preferences and touchscreen date/time pickers.
//! This layer only queues an absolute timestamp. The device layer decides
//! whether the clock may safely be adjusted while measurements are active.
mod calendar;
pub(crate) mod recovery;
use crate::input::geometry::Point;
pub use recovery::RecoveryOutcome;
use recovery::{Phase, Recovery};
mod wheel;
use crate::app::segments::Segments;
use crate::{
    app::App,
    locale::{Key, Locale},
    nav::Page,
    settings,
    touch::Pointer,
};
use air_ui::widget::list::{Item, Line, List, Node, Tone};
pub(crate) use calendar::Choice;
use serde::{Deserialize, Serialize};
use std::time::Duration;
use time::{Date, OffsetDateTime};
use wheel::WheelSnap;

pub(crate) const NO_CLOCK: &str = "--:--";

// Keep the OEM menu order, identifiers and saved offset_min for profile compatibility.
// The actual offset at each instant comes from these embedded IANA rules.
macro_rules! zones {
    ($(($id:literal, $city:expr, $legacy:expr)),+ $(,)?) => {
        pub(crate) const ZONES: &[(&str, Key, i16)] = &[$(($id, $city, $legacy)),+];
        static RULES: &[jiff::tz::TimeZone] = &[$(jiff::tz::get!($id)),+];
    };
}
zones! {
    ("Pacific/Majuro", Key::CityMarshallIslands, 720),
    ("Pacific/Midway", Key::CityMidway, -660),
    ("Pacific/Honolulu", Key::CityHawaii, -600),
    ("America/Anchorage", Key::CityAlaska, -540),
    ("America/Los_Angeles", Key::CityLosAngeles, -480),
    ("America/Tijuana", Key::CityTijuana, -480),
    ("America/Phoenix", Key::CityArizona, -420),
    ("America/Chihuahua", Key::CityChihuahua, -420),
    ("America/Denver", Key::CityDenver, -420),
    ("America/Costa_Rica", Key::CityCentralAmerica, -360),
    ("America/Chicago", Key::CityChicago, -360),
    ("America/Mexico_City", Key::CityMexicoCity, -360),
    ("America/Regina", Key::CitySaskatchewan, -360),
    ("America/Bogota", Key::CityBogota, -300),
    ("America/New_York", Key::CityNewYork, -300),
    ("America/Caracas", Key::CityVenezuela, -240),
    ("America/Barbados", Key::CityBarbados, -240),
    ("America/Manaus", Key::CityManaus, -240),
    ("America/Santiago", Key::CitySantiago, -180),
    ("America/Argentina/Buenos_Aires", Key::CityBuenosAires, -180),
    ("America/Godthab", Key::CityGreenland, -180),
    ("America/Montevideo", Key::CityMontevideo, -120),
    ("Atlantic/South_Georgia", Key::CitySouthGeorgia, -120),
    ("Atlantic/Azores", Key::CityAzores, -60),
    ("Atlantic/Cape_Verde", Key::CityCapeVerde, -60),
    ("Africa/Casablanca", Key::CityCasablanca, 0),
    ("Europe/London", Key::CityLondonDublin, 0),
    ("Europe/Amsterdam", Key::CityAmsterdamBerlin, 60),
    ("Europe/Belgrade", Key::CityBelgrade, 60),
    ("Europe/Brussels", Key::CityBrussels, 60),
    ("Europe/Sarajevo", Key::CitySarajevo, 60),
    ("Africa/Windhoek", Key::CityWindhoek, 120),
    ("Africa/Brazzaville", Key::CityBrazzaville, 60),
    ("Asia/Amman", Key::CityAmman, 120),
    ("Europe/Athens", Key::CityAthens, 120),
    ("Asia/Beirut", Key::CityBeirut, 120),
    ("Africa/Cairo", Key::CityCairo, 120),
    ("Europe/Helsinki", Key::CityHelsinki, 120),
    ("Asia/Jerusalem", Key::CityJerusalem, 120),
    ("Europe/Minsk", Key::CityMinsk, 180),
    ("Africa/Harare", Key::CityHarare, 120),
    ("Asia/Baghdad", Key::CityBaghdad, 180),
    ("Europe/Moscow", Key::CityMoscow, 180),
    ("Asia/Kuwait", Key::CityKuwait, 180),
    ("Africa/Nairobi", Key::CityNairobi, 180),
    ("Asia/Tehran", Key::CityTehran, 210),
    ("Asia/Baku", Key::CityBaku, 240),
    ("Asia/Tbilisi", Key::CityTbilisi, 240),
    ("Asia/Yerevan", Key::CityYerevan, 240),
    ("Asia/Dubai", Key::CityDubai, 240),
    ("Asia/Kabul", Key::CityKabul, 270),
    ("Asia/Karachi", Key::CityKarachi, 300),
    ("Asia/Oral", Key::CityOral, 300),
    ("Asia/Yekaterinburg", Key::CityYekaterinburg, 300),
    ("Asia/Calcutta", Key::CityKolkata, 330),
    ("Asia/Colombo", Key::CitySriLanka, 330),
    ("Asia/Katmandu", Key::CityKathmandu, 345),
    ("Asia/Almaty", Key::CityAlmaty, 360),
    ("Asia/Rangoon", Key::CityYangon, 390),
    ("Asia/Krasnoyarsk", Key::CityKrasnoyarsk, 420),
    ("Asia/Bangkok", Key::CityBangkok, 420),
    ("Asia/Shanghai", Key::CityBeijing, 480),
    ("Asia/Hong_Kong", Key::CityHongKong, 480),
    ("Asia/Irkutsk", Key::CityIrkutsk, 480),
    ("Asia/Kuala_Lumpur", Key::CityKualaLumpur, 480),
    ("Australia/Perth", Key::CityPerth, 480),
    ("Asia/Taipei", Key::CityTaipei, 480),
    ("Asia/Seoul", Key::CitySeoul, 540),
    ("Asia/Tokyo", Key::CityTokyoOsaka, 540),
    ("Asia/Yakutsk", Key::CityYakutsk, 540),
    ("Australia/Adelaide", Key::CityAdelaide, 630),
    ("Australia/Darwin", Key::CityDarwin, 570),
    ("Australia/Brisbane", Key::CityBrisbane, 600),
    ("Australia/Hobart", Key::CityHobart, 660),
    ("Australia/Sydney", Key::CitySydneyCanberra, 660),
    ("Asia/Vladivostok", Key::CityVladivostok, 600),
    ("Pacific/Guam", Key::CityGuam, 600),
    ("Asia/Magadan", Key::CityMagadan, 600),
    ("Pacific/Auckland", Key::CityAuckland, 780),
    ("Pacific/Fiji", Key::CityFiji, 780),
    ("Pacific/Tongatapu", Key::CityTonga, 780),
}

/// What a tap on a line of the main date and time page does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MainAction {
    H24,
    Automatic,
    Zone,
    /// Set the clock from the last known time after it was lost.
    Restore,
    /// Open the date or the time picker.
    Pick(View),
}

/// The main date and time page. `unix` is `None` while the clock is
/// unavailable, and `restore` offers to set it from the last known time.
pub(crate) fn main_list(
    clock: &Clock,
    locale: Locale,
    unix: Option<i64>,
    restore: bool,
    notice: Option<Key>,
) -> List<'static, MainAction> {
    let link = |name: Key, value: String, action| {
        Item::new(
            Line::Link {
                name: locale.text(name),
                value,
            },
            action,
        )
    };
    let plain = |name: Key, value: &str| {
        Item::still(Line::Plain {
            name: locale.text(name),
            value: value.into(),
        })
    };
    let switch = |name: Key, on, action| {
        Item::new(
            Line::Switch {
                name: locale.text(name),
                on,
                available: true,
            },
            action,
        )
    };
    let (_, city, _) = ZONES[clock.zone as usize];
    let minutes = calendar::minutes(clock.zone as usize, unix);
    let zone = format!("{} {}", locale.text(city), gmt(minutes));
    // Setting the clock by hand shows more rows. Without a clock they leave
    // no room for a notice.
    let mut manual = Vec::new();
    let mut notice = notice;
    let zone = if restore {
        let restore = link(Key::RestoreClock, String::new(), MainAction::Restore);
        manual.push(restore.into());
        link(Key::TimeZone, locale.text(city).into(), MainAction::Zone)
    } else if clock.automatic {
        plain(Key::TimeZone, &zone)
    } else {
        let [date, time] = match unix {
            None => {
                notice = None;
                [plain(Key::Date, "--"), plain(Key::Time, NO_CLOCK)]
            }
            Some(unix) => {
                let d = clock.local(unix);
                let time = clock.localized_time(locale, d.hour(), d.minute());
                let date = locale.date(d, true);
                [
                    link(Key::Date, date, MainAction::Pick(View::Date)),
                    link(Key::Time, time, MainAction::Pick(View::Time)),
                ]
            }
        };
        manual.extend([
            date.key("date").under("zone").into(),
            time.key("time").under("zone").into(),
        ]);
        link(Key::TimeZone, zone, MainAction::Zone)
    };
    let notice = notice.map(|key| {
        let tone = match key {
            Key::ClockMayReset | Key::ReviewClock | Key::TimeSyncFailed => Tone::Warning,
            _ => Tone::Muted,
        };
        let text = locale.text(key).into();
        // Two keys, so the notice fades over instead of sliding across the
        // rows that appear.
        let place = if clock.automatic {
            "notice"
        } else {
            "manual notice"
        };
        Item::still(Line::Notice { text, tone }).key(place).into()
    });
    Node::column(vec![
        switch(Key::TimeFormat24, clock.h24, MainAction::H24).into(),
        switch(
            Key::SetAutomatically,
            clock.automatic,
            MainAction::Automatic,
        )
        .into(),
        zone.key("zone").into(),
        Node::column(manual),
        Node::column(notice.into_iter().collect()),
    ])
    .list(settings::LIST.min, settings::WIDTH)
}

/// The time zone list scrolled by `offset`. A row picks its zone. The
/// offsets follow daylight saving time at `unix`.
pub(crate) fn zones(
    zone: u8,
    locale: Locale,
    unix: Option<i64>,
    offset: f32,
) -> List<'static, usize> {
    let items = ZONES
        .iter()
        .enumerate()
        .map(|(i, &(_, city, _))| {
            let line = Line::Pick {
                name: locale.text(city).into(),
                detail: gmt(calendar::minutes(i, unix)),
                picked: i == zone as usize,
            };
            Item::new(line, i)
        })
        .collect();
    List::new(settings::LIST_ROWS, items).scrolled(settings::LIST, offset)
}

pub(crate) fn gmt(minutes: i16) -> String {
    let m = minutes.unsigned_abs();
    format!(
        "GMT{}{:02}:{:02}",
        if minutes < 0 { '-' } else { '+' },
        m / 60,
        m % 60
    )
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Clock {
    pub automatic: bool,
    pub h24: bool,
    pub zone: u8,
    pub offset_min: i16,
}
impl Default for Clock {
    fn default() -> Self {
        Self {
            automatic: true,
            h24: true,
            zone: 42,
            offset_min: 180,
        }
    }
}
impl Clock {
    pub fn from_vendor(ini: &str) -> Self {
        let mut clock = Self::default();
        let mut section = "";
        let mut manual = None;
        let mut auto = None;
        for line in ini.lines().map(str::trim) {
            if line.starts_with('[') {
                section = line;
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim();
            let flag = match value {
                "true" | "1" => Some(true),
                "false" | "0" => Some(false),
                _ => None,
            };
            match key.trim() {
                "is_24h" => clock.h24 = flag.unwrap_or(clock.h24),
                "is_automatically" if section == "[datetime]" => {
                    clock.automatic = flag.unwrap_or(clock.automatic)
                }
                "timezone" if section == "[datetime]" => manual = Some(value),
                "timezone_auto" if section == "[datetime]" => auto = Some(value),
                _ => (),
            }
        }
        let zone = if clock.automatic {
            auto.or(manual)
        } else {
            manual.or(auto)
        };
        if let Some(i) = ZONES.iter().position(|z| Some(z.0) == zone) {
            clock.select(i);
        }
        clock
    }
    pub(crate) fn select(&mut self, index: usize) {
        self.zone = index as u8;
        self.offset_min = ZONES[index].2;
    }
    pub fn valid(self) -> bool {
        ZONES
            .get(self.zone as usize)
            .is_some_and(|z| z.2 == self.offset_min)
    }
    pub fn time_text(self, hour: u8, minute: u8) -> String {
        self.localized_time(Locale::Ru, hour, minute)
    }
    pub fn localized_time(self, locale: Locale, hour: u8, minute: u8) -> String {
        let period = locale.text(if hour < 12 { Key::Am } else { Key::Pm });
        if self.h24 {
            format!("{hour:02}:{minute:02}")
        } else {
            let digits = format!("{:02}:{minute:02}", hour12(hour));
            if locale.chinese() {
                format!("{period} {digits}")
            } else {
                format!("{digits} {period}")
            }
        }
    }
}
fn hour12(h: u8) -> u8 {
    (h + 11) % 12 + 1
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Main,
    Zone,
    Review,
    Date,
    Time,
}

const WHEEL_STEP: f32 = 84.;
const MAX_SCROLL: f32 = settings::top(ZONES.len()) - settings::LIST.max.y;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Field {
    Day,
    Month,
    Year,
    Hour,
    Hour12,
    Minute,
    Period,
}
pub(crate) fn columns(view: View, h24: bool, locale: Locale) -> &'static [(Field, f32, f32)] {
    use Field::*;
    // Last coordinate is the right edge of each hit area.
    match (view, h24) {
        (View::Date, _) if locale.chinese() => {
            &[(Year, 170., 280.), (Month, 385., 490.), (Day, 580., 660.)]
        }
        (View::Date, _) => &[(Day, 150., 240.), (Month, 345., 450.), (Year, 560., 660.)],
        (View::Time, true) => &[(Hour, 210., 360.), (Minute, 510., 660.)],
        (View::Time, false) => &[
            (Period, 135., 210.),
            (Hour12, 310., 410.),
            (Minute, 535., 660.),
        ],
        _ => &[],
    }
}
#[derive(Clone, Copy)]
struct Draft {
    date: Date,
    hour: u8,
    minute: u8,
}
impl Default for Draft {
    fn default() -> Self {
        Self::from_local(OffsetDateTime::UNIX_EPOCH)
    }
}
impl Draft {
    fn from_local(t: OffsetDateTime) -> Self {
        Self {
            date: t.date(),
            hour: t.hour(),
            minute: t.minute(),
        }
    }
    fn shifted(mut self, field: Field, delta: i32) -> Self {
        let wrap = |v: u8, base| (i32::from(v) + delta).rem_euclid(base) as u8;
        let (year, month, day) = self.date.to_calendar_date();
        use Field::*;
        match field {
            Day | Month | Year => {
                let year = if field == Year {
                    2000 + (year - 2000 + delta).rem_euclid(100)
                } else {
                    year
                };
                let month = if field == Month {
                    time::Month::try_from(wrap(month as u8 - 1, 12) + 1).unwrap()
                } else {
                    month
                };
                let max = month.length(year);
                let day = if field == Day {
                    wrap(day - 1, i32::from(max)) + 1
                } else {
                    day.min(max)
                };
                self.date = Date::from_calendar_date(year, month, day)
                    .expect("bounded calendar components");
            }
            Hour => self.hour = wrap(self.hour, 24),
            Minute => self.minute = wrap(self.minute, 60),
            Hour12 => self.hour = self.hour / 12 * 12 + wrap(self.hour % 12, 12),
            Period => {
                self.hour =
                    self.hour % 12 + 12 * (i32::from(self.hour / 12) + delta).clamp(0, 1) as u8
            }
        }
        self
    }
    fn display(self, field: Field, delta: i32, locale: Locale) -> String {
        use Field::*;
        match field {
            Period => locale
                .text(match i32::from(self.hour / 12) + delta {
                    0 => Key::Am,
                    1 => Key::Pm,
                    _ => Key::Empty,
                })
                .into(),
            Day => format!("{:02}", self.shifted(field, delta).date.day()),
            Month => locale
                .text(
                    [
                        Key::MonthJan,
                        Key::MonthFeb,
                        Key::MonthMar,
                        Key::MonthApr,
                        Key::MonthMay,
                        Key::MonthJun,
                        Key::MonthJul,
                        Key::MonthAug,
                        Key::MonthSep,
                        Key::MonthOct,
                        Key::MonthNov,
                        Key::MonthDec,
                    ][self.shifted(field, delta).date.month() as usize - 1],
                )
                .into(),
            Year => self.shifted(field, delta).date.year().to_string(),
            Hour => format!("{:02}", self.shifted(field, delta).hour),
            Hour12 => format!("{:02}", hour12(self.shifted(field, delta).hour)),
            Minute => format!("{:02}", self.shifted(field, delta).minute),
        }
    }
    fn choice(self, view: View, clock: Clock, unix: i64) -> Option<Choice> {
        let local = clock.local(unix);
        let t = match view {
            View::Date => self.date.with_time(local.time()),
            View::Time => local.date().with_hms(self.hour, self.minute, 0).ok()?,
            _ => return None,
        };
        clock.resolve(t)
    }
}

#[derive(Clone, Copy)]
struct Contact {
    start: Point,
    stopped: bool,
    shift: f32,
    scrolling: bool,
    dragged: bool,
    draft: Draft,
    scroll: f32,
}
#[derive(Default)]
pub struct Editor {
    pub pending: Option<i64>,
    pub(crate) recovery: Recovery,
    rtc_unconfirmed: bool,
    /// What the station said last about the hardware clock.
    rtc_saved: Option<bool>,
    time_sync: Option<Key>,
    pub(crate) second_occurrence: bool,
    pub(crate) scroll: f32,
    draft: Draft,
    contact: Option<Contact>,
    snap: Option<WheelSnap>,
    pub(crate) wheel: Option<Field>,
    pub(crate) shift: f32,
}
impl Editor {
    /// A later network sync can save what a manual date could not. Only a
    /// change counts: a frame from before the manual date says nothing.
    pub(crate) fn update_rtc(&mut self, saved: Option<bool>) {
        if saved != self.rtc_saved {
            self.rtc_saved = saved;
            self.rtc_unconfirmed = saved.map_or(self.rtc_unconfirmed, |saved| !saved);
        }
    }

    pub(crate) fn begin_night(&mut self, minutes: u16) {
        self.cancel();
        self.draft.hour = (minutes / 60) as u8;
        self.draft.minute = (minutes % 60) as u8;
    }
    pub(crate) fn night_minutes(&self) -> u16 {
        u16::from(self.draft.hour) * 60 + u16::from(self.draft.minute)
    }
    pub fn touching(&self) -> bool {
        self.contact.is_some()
    }
    pub(crate) fn wheel_text(&self, field: Field, row: i32, locale: Locale) -> String {
        self.draft.display(field, row, locale)
    }
    fn stop(&mut self) {
        self.wheel = None;
        self.shift = 0.;
        self.snap = None;
    }
    fn begin(&mut self, point: Point, stopped: bool, wheel: Option<Field>) {
        if stopped && wheel.is_some() && self.wheel == wheel {
            // Freeze the exact painted position until the finger moves or lifts.
            self.snap = None;
        } else {
            self.stop();
        }
        self.contact = Some(Contact {
            start: point,
            stopped,
            shift: self.shift,
            scrolling: false,
            dragged: false,
            draft: self.draft,
            scroll: self.scroll,
        });
    }
    pub(crate) fn cancel(&mut self) {
        if let Some(c) = self.contact.take() {
            self.scroll = c.scroll;
            self.draft = c.draft;
        }
        self.stop();
    }
}

impl App {
    pub(crate) fn update_time_sync(&mut self, status: Option<&str>, error: Option<&str>) {
        self.editors.datetime.time_sync = match status {
            Some("checking") => Some(Key::TimeSyncChecking),
            Some("synced") => Some(Key::TimeSynced),
            Some("unavailable") => Some(match error {
                Some("network_pending") => Key::TimeNetworkWait,
                Some("retry_wait" | "server_backoff") => Key::TimeSyncLater,
                Some("dns" | "no_public_ipv4") => Key::TimeDnsError,
                _ => Key::TimeServerUnavailable,
            }),
            Some("conflict") => Some(Key::ReviewClock),
            Some("failed") => Some(Key::TimeSyncFailed),
            _ => None,
        };
    }

    pub(crate) fn clock_notice(&self) -> Option<Key> {
        self.notice_for(&self.screen.prefs.clock)
    }

    fn notice_for(&self, clock: &Clock) -> Option<Key> {
        if !self.screen.clock_unavailable && self.editors.datetime.rtc_unconfirmed {
            Some(Key::ClockMayReset)
        } else if clock.automatic {
            self.editors.datetime.time_sync
        } else {
            None
        }
    }

    /// Slide the rows that the automatic switch shows or hides.
    pub(crate) fn rearrange_clock_rows(&mut self, before: &Clock) {
        let locale = self.screen.prefs.locale;
        let unix = (!self.screen.clock_unavailable).then_some(self.screen.unix);
        let restore = unix.is_none() && self.editors.datetime.recovery.min_ms.is_some();
        let [before, after] = [before, &self.screen.prefs.clock]
            .map(|clock| main_list(clock, locale, unix, restore, self.notice_for(clock)));
        self.navigation.motion.rearrange(&before, &after);
    }

    pub(crate) fn open_zone_picker(&mut self) {
        let zone = f32::from(self.screen.prefs.clock.zone);
        self.editors.datetime.scroll = ((zone - 3.) * settings::PITCH).clamp(0., MAX_SCROLL);
        self.navigation.page = Page::DateTime(View::Zone);
    }

    pub fn datetime_tick(&mut self, now: Duration) -> bool {
        let editor = &mut self.editors.datetime;
        if self.navigation.page == Page::DateTime(View::Zone) {
            self.navigation.motion.now = now;
            let Some(scroll) = self.navigation.motion.coast(MAX_SCROLL) else {
                return false;
            };
            editor.scroll = scroll;
            return true;
        }
        editor.tick_wheel(now)
    }
    pub fn datetime_input(&mut self, view: View, event: Pointer, now: Duration) -> bool {
        let shortcut = self.settings_shortcut();
        let night = matches!(self.navigation.page, Page::NightTime(_) | Page::Pm25Time(_));
        let parent = match self.navigation.page {
            Page::Pm25Time(_) => Page::Pm25Window,
            _ => Page::Night,
        };
        let e = &mut self.editors.datetime;
        let clock = &mut self.screen.prefs.clock;
        let unavailable = self.screen.clock_unavailable;
        let restore = unavailable && e.recovery.min_ms.is_some();
        let unix = (!unavailable).then_some(self.screen.unix);
        if e.recovery.busy() && view == View::Review {
            e.cancel();
            return false;
        }
        let wheel_at = |point: Point| {
            if !(60.0..660.).contains(&point.x) || !(210.0..630.).contains(&point.y) {
                return None;
            }
            columns(view, clock.h24, self.screen.prefs.locale)
                .iter()
                .find(|c| point.x < c.2)
                .map(|c| c.0)
        };
        let pos = match event {
            Pointer::Cancel => {
                self.navigation.motion.cancel();
                e.cancel();
                return true;
            }
            Pointer::Down(point) => {
                // Capture the last visible row. A tap to stop a moving
                // selector should not pick the row under the fingertip.
                let stopped = if view == View::Zone {
                    self.navigation.motion.down(now, e.scroll) && point.inside(settings::LIST)
                } else if wheel_at(point).is_some() {
                    self.navigation.motion.down(now, 0.);
                    e.snap.is_some_and(|s| s.kinetic)
                } else {
                    false
                };
                let changed = stopped || e.snap.is_some();
                e.begin(point, stopped, wheel_at(point));
                return changed;
            }
            Pointer::Move(point) | Pointer::Up(point) => point,
        };
        let Some(mut contact) = e.contact.take() else {
            return false;
        };
        let start = contact.start;
        let delta = pos - start;
        let vertical = delta.y.abs() > delta.x.abs();
        let wheel = wheel_at(start);
        if !contact.dragged
            && vertical
            && delta.y.abs() >= 8.
            && ((view == View::Zone && start.inside(settings::LIST)) || wheel.is_some())
        {
            contact.scrolling = true;
        }
        contact.dragged |= contact.scrolling || delta.x.abs().max(delta.y.abs()) >= 16.;
        let released = matches!(event, Pointer::Up(_));
        if !released {
            e.contact = Some(contact);
        }
        if contact.scrolling && view == View::Zone {
            e.scroll = self.navigation.motion.scroll_list(
                now,
                contact.scroll - delta.y,
                MAX_SCROLL,
                released,
                false,
            );
            return true;
        }
        if let Some(field) = wheel {
            if contact.scrolling {
                let dy = -delta.y;
                let distance = dy - contact.shift;
                let speed = self.navigation.motion.velocity(now, dy, released);
                e.position(contact.draft, field, distance);
                if released {
                    e.release_wheel(contact.draft, field, distance, speed, now);
                }
                return true;
            }
            if released && !contact.dragged {
                if contact.stopped {
                    e.release_wheel(contact.draft, field, 0., 0., now);
                } else {
                    e.tap_wheel(contact.draft, field, pos.y - 420., now);
                }
                return true;
            }
        }
        if !released {
            return false;
        }
        let hit = |x: f32, y: f32, w: f32, h: f32| {
            [start, pos]
                .iter()
                .all(|p| (x..x + w).contains(&p.x) && (y..y + h).contains(&p.y))
        };
        if let Some(target) = shortcut.filter(|_| {
            !contact.dragged
                && !contact.stopped
                && start.inside(crate::nav::SETTINGS_SHORTCUT)
                && pos.inside(crate::nav::SETTINGS_SHORTCUT)
        }) {
            e.cancel();
            self.follow_settings_shortcut(target);
            return true;
        }
        if self.navigation.page.swipes_back(start, pos)
            || (!contact.dragged && hit(0., 0., 120., 120.))
        {
            e.cancel();
            if view == View::Zone && self.screen.prefs.setup_pending {
                self.navigation
                    .step_back(Page::Location(crate::location::View::Main));
                return true;
            }
            let back = e.back(view);
            self.navigation.go_back(if night { parent } else { back });
            return true;
        }
        if contact.dragged {
            return false;
        }
        // A schedule stores wall-clock minutes, independent of the current
        // date, DST gaps, clock recovery, and automatic time synchronisation.
        if let Page::NightTime(from) = self.navigation.page {
            if !hit(600., 0., 120., 120.) {
                return false;
            }
            if from {
                self.screen.prefs.from = e.night_minutes();
            } else {
                self.screen.prefs.to = e.night_minutes();
            }
            self.navigation.step_back(Page::Night);
            return true;
        }
        if let Page::Pm25Time(from) = self.navigation.page {
            if !hit(600., 0., 120., 120.) {
                return false;
            }
            if from {
                self.screen.prefs.pm25.from = e.night_minutes();
            } else {
                self.screen.prefs.pm25.to = e.night_minutes();
            }
            self.navigation.step_back(Page::Pm25Window);
            return true;
        }
        if view == View::Review {
            if let Phase::Review(utc) | Phase::Failed(utc) = e.recovery.phase {
                if restore && e.recovery.valid(utc) && settings::footer_tapped(start, pos) {
                    e.recovery.phase = Phase::Queued(utc);
                    return true;
                }
            }
            return false;
        }
        let picker = matches!(view, View::Date | View::Time)
            && (e.recovering() || (!clock.automatic && !unavailable));
        if picker && hit(600., 0., 120., 120.) {
            if e.recovering() && view == View::Date {
                self.navigation.page = Page::DateTime(View::Time);
                return true;
            }
            let picked = match e.choice(view, *clock, unix) {
                Some(Choice::Single(s)) => s,
                Some(Choice::Fold { first, second }) => {
                    if e.second_occurrence {
                        second
                    } else {
                        first
                    }
                }
                _ => return false,
            };
            if e.recovering() {
                e.recovery.phase = Phase::Review(picked);
                self.navigation.page = Page::DateTime(View::Review);
            } else {
                e.pending = Some(picked);
                self.navigation.step_back(Page::DateTime(View::Main));
            }
            return true;
        }
        if picker
            && !(e.recovering() && view == View::Date)
            && matches!(e.choice(view, *clock, unix), Some(Choice::Fold { .. }))
        {
            if let Some(second) = Segments::Occurrence.pick(start, pos) {
                if e.second_occurrence != second {
                    e.second_occurrence = second;
                    self.navigation
                        .motion
                        .select_segment(Segments::Occurrence, second);
                }
                return true;
            }
        }
        if view == View::Zone
            && !contact.stopped
            && (!clock.automatic || restore || self.screen.prefs.setup_pending)
        {
            let Some(&index) =
                zones(clock.zone, self.screen.prefs.locale, None, e.scroll).tap(start, pos)
            else {
                return false;
            };
            clock.select(index);
            if self.screen.prefs.setup_pending {
                self.editors.location.check_zone = false;
                self.navigation
                    .step_back(Page::Location(crate::location::View::Main));
            }
            return true;
        }
        if view != View::Main {
            return false;
        }
        let locale = self.screen.prefs.locale;
        let Some(action) = main_list(clock, locale, unix, restore, None)
            .tap(start, pos)
            .copied()
        else {
            return false;
        };
        match action {
            MainAction::H24 => clock.h24 = !clock.h24,
            MainAction::Automatic => clock.automatic = !clock.automatic,
            MainAction::Restore if e.begin_recovery(*clock) => {
                self.navigation.page = Page::DateTime(View::Date)
            }
            MainAction::Restore => return false,
            MainAction::Zone => self.open_zone_picker(),
            MainAction::Pick(picker) => {
                e.draft = Draft::from_local(clock.local(self.screen.unix));
                if picker == View::Date && !(2000..=2099).contains(&e.draft.date.year()) {
                    e.draft.date = e
                        .draft
                        .date
                        .replace_year(2000)
                        .expect("2000 is a leap year");
                }
                e.second_occurrence = matches!(
                    e.draft.choice(picker, *clock, self.screen.unix),
                    Some(Choice::Fold { second, .. }) if clock.offset_seconds(second) == clock.offset_seconds(self.screen.unix)
                );
                self.navigation.page = Page::DateTime(picker);
            }
        }
        true
    }
}
fn back(view: View) -> Page {
    if view == View::Main {
        Page::Menu
    } else {
        Page::DateTime(View::Main)
    }
}

#[cfg(test)]
mod tests;
