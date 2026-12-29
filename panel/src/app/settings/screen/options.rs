//! Per-face preferences are independent of which screensaver is selected.
use super::{Preferences, EYES};
use crate::{
    app::App,
    input::geometry::Point,
    locale::{Key, Locale},
    nav::Page,
    settings, SENSORS,
};
use air_ui::widget::list::{Item, Line, List, Tone};
use serde::{Deserialize, Serialize};

// Nine columns by sixteen rows, most significant bit on the left.
#[rustfmt::skip]
pub(crate) const DIGITS: [[u16; 16]; 10] = [
    [0x07c, 0x0fe, 0x1c7, 0x183, 0x183, 0x183, 0x183, 0x183, 0x183, 0x183, 0x183, 0x183, 0x183, 0x1c7, 0x0fe, 0x07c], // 0
    [0x018, 0x038, 0x078, 0x0f8, 0x0d8, 0x018, 0x018, 0x018, 0x018, 0x018, 0x018, 0x018, 0x018, 0x018, 0x018, 0x018], // 1
    [0x07c, 0x0fe, 0x1c7, 0x183, 0x003, 0x003, 0x007, 0x00e, 0x01c, 0x038, 0x070, 0x0e0, 0x1c0, 0x180, 0x1ff, 0x1ff], // 2
    [0x07c, 0x0fe, 0x1c7, 0x183, 0x003, 0x007, 0x00e, 0x03c, 0x03e, 0x007, 0x003, 0x003, 0x183, 0x1c7, 0x0fe, 0x07c], // 3
    [0x00c, 0x01c, 0x01c, 0x03c, 0x06c, 0x06c, 0x0cc, 0x0cc, 0x18c, 0x18c, 0x1ff, 0x1ff, 0x00c, 0x00c, 0x00c, 0x00c], // 4
    [0x1ff, 0x1ff, 0x180, 0x180, 0x180, 0x1bc, 0x1fe, 0x1c7, 0x003, 0x003, 0x003, 0x003, 0x183, 0x1c7, 0x0fe, 0x07c], // 5
    [0x07c, 0x0fe, 0x1c7, 0x183, 0x180, 0x180, 0x1bc, 0x1fe, 0x1c7, 0x183, 0x183, 0x183, 0x183, 0x1c7, 0x0fe, 0x07c], // 6
    [0x1ff, 0x1ff, 0x003, 0x007, 0x006, 0x00e, 0x00c, 0x01c, 0x018, 0x038, 0x030, 0x070, 0x060, 0x060, 0x060, 0x060], // 7
    [0x07c, 0x0fe, 0x1c7, 0x183, 0x183, 0x183, 0x0c6, 0x07c, 0x0fe, 0x1c7, 0x183, 0x183, 0x183, 0x1c7, 0x0fe, 0x07c], // 8
    [0x07c, 0x0fe, 0x1c7, 0x183, 0x183, 0x183, 0x183, 0x1c7, 0x0ff, 0x07b, 0x003, 0x003, 0x183, 0x1c7, 0x0fe, 0x07c], // 9
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GridSize {
    Large,
    #[default]
    Medium,
    Small,
}

impl GridSize {
    pub(crate) const ALL: [Self; 3] = [Self::Large, Self::Medium, Self::Small];

    pub(crate) fn cells(self) -> usize {
        match self {
            Self::Large => 48,
            Self::Medium => 60,
            Self::Small => 72,
        }
    }

    pub(crate) fn label(self, locale: Locale) -> String {
        let key = match self {
            Self::Large => Key::GridLarge,
            Self::Medium => Key::GridMedium,
            Self::Small => Key::GridSmall,
        };
        let n = self.cells();
        format!("{} · {n}×{n}", locale.text(key))
    }

    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Clock {
    Wake,
    #[default]
    Always,
    Never,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sleep {
    #[default]
    One,
    Two,
    Five,
    Never,
}

impl Sleep {
    pub(crate) const ALL: [Self; 4] = [Self::One, Self::Two, Self::Five, Self::Never];

    pub fn seconds(self) -> Option<u64> {
        match self {
            Self::One => Some(60),
            Self::Two => Some(120),
            Self::Five => Some(300),
            Self::Never => None,
        }
    }

    pub(crate) fn label(self, locale: Locale) -> String {
        self.seconds().map_or_else(
            || locale.text(Key::Never).into(),
            |s| format!("{} {}", s / 60, locale.text(Key::MinuteShort)),
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FullClockDelay {
    FiveSeconds,
    #[default]
    FifteenSeconds,
    ThirtySeconds,
    OneMinute,
    Never,
}

impl FullClockDelay {
    pub(crate) const ALL: [Self; 5] = [
        Self::FiveSeconds,
        Self::FifteenSeconds,
        Self::ThirtySeconds,
        Self::OneMinute,
        Self::Never,
    ];

    pub(crate) fn seconds(self) -> Option<u64> {
        match self {
            Self::FiveSeconds => Some(5),
            Self::FifteenSeconds => Some(15),
            Self::ThirtySeconds => Some(30),
            Self::OneMinute => Some(60),
            Self::Never => None,
        }
    }

    pub(crate) fn label(self, locale: Locale) -> String {
        match self.seconds() {
            None => locale.text(Key::Never).into(),
            Some(60) => format!("1 {}", locale.text(Key::MinuteShort)),
            Some(seconds) => format!("{seconds} {}", locale.text(Key::SecondShort)),
        }
    }

    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Dial {
    pub hide_weather: bool,
    pub hidden: [bool; 5],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Options {
    #[serde(skip_serializing_if = "GridSize::is_default")]
    pub grid: GridSize,
    pub clock: Clock,
    #[serde(skip_serializing_if = "FullClockDelay::is_default")]
    pub full_clock_delay: FullClockDelay,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub date: bool,
    pub weather: bool,
    pub reading: Option<usize>,
    pub changes: bool,
    pub shadow: bool,
    pub sleep: Sleep,
    pub analog: Dial,
    pub flip: Dial,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            grid: GridSize::default(),
            clock: Clock::Always,
            full_clock_delay: FullClockDelay::default(),
            date: false,
            weather: true,
            reading: Some(air_offsets::CO2),
            changes: true,
            shadow: true,
            sleep: Sleep::One,
            analog: Dial::default(),
            flip: Dial::default(),
        }
    }
}

impl Options {
    pub(crate) fn can_show_full_clock(&self) -> bool {
        self.clock == Clock::Always && self.sleep != Sleep::Never
    }

    pub(crate) fn visible_reading(&self, prefs: &Preferences) -> Option<usize> {
        self.reading
            .filter(|&i| prefs.hidden_cards.get(i) == Some(&false))
    }

    pub(crate) fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Eyes,
    Analog,
    Flip,
    Grid,
    Clock,
    FullClock,
    Reading,
    Sleep,
}

impl View {
    pub fn for_saver(kind: u8) -> Option<Self> {
        match kind {
            EYES => Some(Self::Eyes),
            0 => Some(Self::Analog),
            2 => Some(Self::Flip),
            _ => None,
        }
    }

    pub fn parent(self) -> Page {
        match self {
            Self::FullClock => Page::SaverOptions(Self::Clock),
            Self::Grid | Self::Clock | Self::Reading | Self::Sleep => {
                Page::SaverOptions(Self::Eyes)
            }
            _ => Page::Saver,
        }
    }

    pub fn title(self) -> Key {
        match self {
            Self::Eyes => Key::Eyes,
            Self::Analog => Key::AnalogClock,
            Self::Flip => Key::FlipClockWithReadings,
            Self::Grid => Key::SaverGrid,
            Self::Clock => Key::SaverClock,
            Self::FullClock => Key::SaverFullClock,
            Self::Reading => Key::SaverReading,
            Self::Sleep => Key::SaverSleep,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Open(View),
    Date,
    Weather,
    Changes,
    Shadow,
    Sensor(usize),
    Grid(GridSize),
    Clock(Clock),
    FullClock(FullClockDelay),
    Reading(Option<usize>),
    Sleep(Sleep),
}

impl Clock {
    pub(crate) const ALL: [Self; 3] = [Self::Always, Self::Wake, Self::Never];

    pub(crate) fn label(self) -> Key {
        match self {
            Self::Always => Key::SaverAlways,
            Self::Wake => Key::SaverWake,
            Self::Never => Key::Never,
        }
    }
}

pub(crate) fn list(view: View, prefs: &Preferences) -> List<'static, Action> {
    let locale = prefs.locale;
    let t = |key| locale.text(key);
    let o = &prefs.saver_options;
    let selected = o.visible_reading(prefs);
    let link = |v: View, value| {
        Item::new(
            Line::Link {
                name: t(v.title()),
                value,
            },
            Action::Open(v),
        )
    };
    let choice = |name, chosen, action| {
        Item::new(
            Line::Choice {
                name,
                detail: "",
                chosen,
            },
            action,
        )
    };
    let switch = |name, on, action| {
        Item::new(
            Line::Switch {
                name,
                on,
                available: true,
            },
            action,
        )
    };
    let reading = |i: Option<usize>| match i {
        None => t(Key::Disabled),
        Some(air_offsets::CO2) => "CO2",
        Some(i) => t(crate::sensor::name(SENSORS[i])),
    };
    let items = match view {
        View::Eyes => vec![
            link(View::Clock, t(o.clock.label()).into()),
            switch(t(Key::SaverWeather), o.weather, Action::Weather),
            link(View::Reading, reading(selected).into()),
            link(View::Grid, o.grid.label(locale)),
            switch(t(Key::SaverChanges), o.changes, Action::Changes),
            switch(t(Key::SaverShadow), o.shadow, Action::Shadow),
            link(View::Sleep, o.sleep.label(locale)),
        ],
        View::Clock => {
            let mut rows: Vec<_> = Clock::ALL
                .into_iter()
                .map(|mode| choice(t(mode.label()).into(), o.clock == mode, Action::Clock(mode)))
                .collect();
            if o.clock != Clock::Never {
                rows.push(switch(t(Key::Date), o.date, Action::Date).key("date"));
            }
            if o.can_show_full_clock() {
                rows.push(
                    link(View::FullClock, o.full_clock_delay.label(locale)).key("full_clock"),
                );
                let hint = if o.full_clock_delay == FullClockDelay::Never {
                    Key::SaverSmallClock
                } else {
                    Key::SaverAfterSleep
                };
                rows.push(
                    Item::still(Line::Paragraph {
                        text: t(hint).into(),
                        tone: Tone::Muted,
                    })
                    .key("full_clock_hint"),
                );
            }
            rows
        }
        View::Grid => GridSize::ALL
            .into_iter()
            .map(|size| choice(size.label(locale), o.grid == size, Action::Grid(size)))
            .collect(),
        View::FullClock => FullClockDelay::ALL
            .into_iter()
            .map(|delay| {
                choice(
                    delay.label(locale),
                    o.full_clock_delay == delay,
                    Action::FullClock(delay),
                )
            })
            .collect(),
        View::Sleep => Sleep::ALL
            .into_iter()
            .map(|s| choice(s.label(locale), o.sleep == s, Action::Sleep(s)))
            .collect(),
        View::Reading => (0..SENSORS.len())
            .filter(|&i| !prefs.hidden_cards[i])
            .map(Some)
            .chain([None])
            .map(|i| choice(reading(i).into(), selected == i, Action::Reading(i)))
            .collect(),
        View::Analog | View::Flip => {
            let dial = if view == View::Analog {
                o.analog
            } else {
                o.flip
            };
            let mut rows = vec![switch(
                t(Key::SaverWeather),
                !dial.hide_weather,
                Action::Weather,
            )];
            rows.extend(
                (0..SENSORS.len())
                    .map(|i| switch(reading(Some(i)), !dial.hidden[i], Action::Sensor(i))),
            );
            rows
        }
    };
    List::new(settings::LIST_ROWS, items)
}

impl App {
    pub(crate) fn saver_options_input(&mut self, view: View, start: Point, end: Point) -> bool {
        let mut rows = list(view, &self.screen.prefs);
        if view == View::Eyes {
            rows = rows.scrolled(settings::LIST, self.navigation.scroll);
        }
        let Some(&action) = rows.tap(start, end) else {
            return false;
        };
        // Use the displayed state, including switches backed by a hide flag.
        if let Some(i) = rows
            .items
            .iter()
            .position(|item| item.action == Some(action))
        {
            if let Line::Switch { on, .. } = rows.items[i].line {
                self.navigation.motion.switched(rows.row(i).center().y, !on);
            }
        }
        let o = &mut self.screen.prefs.saver_options;
        let dial = if view == View::Analog {
            &mut o.analog
        } else {
            &mut o.flip
        };
        match action {
            Action::Open(page) => self.navigation.page = Page::SaverOptions(page),
            Action::Weather if view == View::Eyes => o.weather = !o.weather,
            Action::Date => o.date = !o.date,
            Action::Changes => o.changes = !o.changes,
            Action::Shadow => o.shadow = !o.shadow,
            Action::Weather => dial.hide_weather = !dial.hide_weather,
            Action::Sensor(i) => dial.hidden[i] = !dial.hidden[i],
            Action::Clock(mode) => {
                o.clock = mode;
                self.navigation
                    .motion
                    .rearrange(&rows, &list(view, &self.screen.prefs));
            }
            Action::Grid(size) => o.grid = size,
            Action::FullClock(delay) => o.full_clock_delay = delay,
            Action::Sleep(sleep) => o.sleep = sleep,
            Action::Reading(reading) => o.reading = reading,
        }
        true
    }
}

#[cfg(test)]
mod tests;
