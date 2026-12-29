//! What the PM2.5 fan does in the screen's night window. The station applies
//! the schedule with the same guarded power-off as a user stop. The page shows
//! a switch for measuring at night and an interval chosen on its own page.
use crate::input::geometry::Point;
use crate::locale::{Key, Locale};
use crate::nav::Page;
use crate::screen::Preferences;
use air_offsets::profile::pm25::{minutes, Night, MINUTES};
use air_ui::widget::list::{Item, Line, List, Tone};

/// The rows of the interval page: continuous, then each allowed interval.
pub(crate) const CHOICES: [(Night, u16); 4] = [
    (Night::Continuous, 0),
    (Night::Quarterly, MINUTES[0]),
    (Night::Quarterly, MINUTES[1]),
    (Night::Quarterly, MINUTES[2]),
];

pub fn chosen(prefs: &Preferences, row: usize) -> bool {
    let (night, m) = CHOICES[row];
    prefs.pm25.interval() == night
        && (night != Night::Quarterly || minutes(prefs.pm25.night_minutes) == m)
}

pub fn choose(prefs: &mut Preferences, row: usize) {
    let (night, m) = CHOICES[row];
    prefs.pm25.choose_interval(night, m);
}

pub fn name(night: Night, saved_minutes: u16, locale: Locale) -> String {
    match night {
        Night::Quarterly => locale
            .text(Key::Pm25NightQuarterly)
            .replace("{n}", &minutes(saved_minutes).to_string()),
        _ => locale.text(Key::Pm25NightContinuous).into(),
    }
}

/// What a tap on a line of the PM2.5 pages does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Turn the PM2.5 sensor on or off.
    Sensor,
    /// Measure at night or pause for the night window.
    Night,
    OpenInterval,
    OpenWindow,
    /// Follow the screen's night window or use an own one.
    OwnWindow,
    /// Open the screen's night settings.
    ScreenNight,
    /// Edit the start or the end of the own window.
    Edit {
        from: bool,
    },
    /// Pick the interval of the row.
    Choose(usize),
}

/// The action of a tap that started and ended on one line of `page`.
pub(crate) fn tapped(
    page: Page,
    prefs: &Preferences,
    can_pm25: bool,
    start: Point,
    end: Point,
) -> Option<Action> {
    list(page, prefs, can_pm25)?.tap(start, end).copied()
}

/// The lines of a PM2.5 page, or `None` for other pages. The page
/// writes the sensor status into the blank last line of the sensor page,
/// below the settings, so that no row moves when the status changes.
pub fn list(page: Page, prefs: &Preferences, can_pm25: bool) -> Option<List<'static, Action>> {
    let locale = prefs.locale;
    let clock = |m: u16| {
        prefs
            .clock
            .localized_time(locale, (m / 60) as u8, (m % 60) as u8)
    };
    let link = |name: Key, value: String, action| {
        Item::new(
            Line::Link {
                name: locale.text(name),
                value,
            },
            action,
        )
    };
    let switch = |name: Key, on, available, action| {
        Item::new(
            Line::Switch {
                name: locale.text(name),
                on,
                available,
            },
            action,
        )
    };
    let mut items = Vec::new();
    match page {
        Page::Pm25 => {
            items.push(
                switch(
                    Key::EnablePm25,
                    prefs.pm25.enabled,
                    can_pm25 || prefs.pm25.enabled,
                    Action::Sensor,
                )
                .key("sensor"),
            );
            // The night settings mean nothing without the sensor.
            if prefs.pm25.enabled {
                let night = prefs.pm25.measuring_at_night();
                items.push(
                    switch(Key::Pm25MeasureAtNight, night, true, Action::Night)
                        .key("night")
                        .under("sensor"),
                );
                if night {
                    let value = name(prefs.pm25.interval(), prefs.pm25.night_minutes, locale);
                    items.push(
                        link(Key::Pm25NightInterval, value, Action::OpenInterval)
                            .key("interval")
                            .under("night"),
                    );
                    let (from, to) = prefs.pm25.window((prefs.from, prefs.to));
                    let value = format!("{} - {}", clock(from), clock(to));
                    items.push(
                        link(Key::AtNight, value, Action::OpenWindow)
                            .key("window")
                            .under("night"),
                    );
                }
            }
            // The reading follows the schedule rows. When the sensor itself
            // is off there is no reading to slide through the other rows.
            let status = Item::still(Line::Blank);
            items.push(if prefs.pm25.enabled {
                status.key("reading")
            } else {
                status
            });
        }
        Page::Pm25Window => {
            items.push(switch(
                Key::Pm25ScreenNight,
                !prefs.pm25.own_night,
                true,
                Action::OwnWindow,
            ));
            if prefs.pm25.own_night {
                items.push(
                    link(
                        Key::NightFrom,
                        clock(prefs.pm25.from),
                        Action::Edit { from: true },
                    )
                    .key("from"),
                );
                items.push(
                    link(
                        Key::NightUntil,
                        clock(prefs.pm25.to),
                        Action::Edit { from: false },
                    )
                    .key("until"),
                );
            } else {
                let value = format!("{} - {}", clock(prefs.from), clock(prefs.to));
                items.push(link(Key::AutoScreenOff, value, Action::ScreenNight).key("screen"));
                if !prefs.night {
                    items.push(
                        Item::still(Line::Note {
                            text: locale.text(Key::Pm25ScreenNightOff).into(),
                            tone: Tone::Muted,
                        })
                        .key("note"),
                    );
                }
            }
        }
        Page::Pm25Interval => {
            for (row, (night, m)) in CHOICES.into_iter().enumerate() {
                items.push(Item::new(
                    Line::Choice {
                        name: name(night, m, locale),
                        detail: "",
                        chosen: chosen(prefs, row),
                    },
                    Action::Choose(row),
                ));
            }
        }
        _ => return None,
    }
    Some(List::new(super::LIST_ROWS, items))
}

#[cfg(test)]
mod tests;
