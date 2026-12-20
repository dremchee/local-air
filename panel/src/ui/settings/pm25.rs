//! What the PM2.5 fan does in the screen's night window. The station applies
//! the schedule with the same guarded power-off as a user stop. The page shows
//! a switch for measuring at night and an interval chosen on its own page.
use super::MUTED;
use crate::locale::{Key, Locale};
use crate::nav::Page;
use crate::screen::Preferences;
use air_ui::widget::list::{Item, Line, List};
use egui::Color32;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Night {
    /// Off for the whole window.
    Paused,
    /// About 90 s around each interval boundary, so the history keeps a value.
    Quarterly,
    /// Unknown names read as continuous measuring.
    #[default]
    #[serde(other)]
    Continuous,
}

/// Run intervals in minutes.
pub const MINUTES: [u16; 3] = [15, 30, 60];

/// The rows of the interval page: continuous, then each interval.
pub const CHOICES: [(Night, u16); 4] = [
    (Night::Continuous, 0),
    (Night::Quarterly, 15),
    (Night::Quarterly, 30),
    (Night::Quarterly, 60),
];

pub fn minutes(saved: u16) -> u16 {
    MINUTES
        .into_iter()
        .find(|&m| m == saved)
        .unwrap_or(MINUTES[0])
}

/// The night switch.
pub fn measuring(prefs: &Preferences) -> bool {
    prefs.pm25_night != Night::Paused
}

/// The interval shown and restored by the switch, never Paused.
pub fn interval(prefs: &Preferences) -> Night {
    match (prefs.pm25_night, prefs.pm25_night_last) {
        (Night::Paused, Night::Paused) => Night::Continuous,
        (Night::Paused, last) => last,
        (night, _) => night,
    }
}

pub fn toggle(prefs: &mut Preferences) {
    if measuring(prefs) {
        prefs.pm25_night_last = prefs.pm25_night;
        prefs.pm25_night = Night::Paused;
    } else {
        prefs.pm25_night = interval(prefs);
    }
}

/// The night window the station applies, in local minutes.
pub fn window(prefs: &Preferences) -> (u16, u16) {
    if prefs.pm25_own_night {
        (prefs.pm25_from, prefs.pm25_to)
    } else {
        (prefs.from, prefs.to)
    }
}

pub fn chosen(prefs: &Preferences, row: usize) -> bool {
    let (night, m) = CHOICES[row];
    interval(prefs) == night
        && (night != Night::Quarterly || minutes(prefs.pm25_night_minutes) == m)
}

pub fn choose(prefs: &mut Preferences, row: usize) {
    let (night, m) = CHOICES[row];
    if night == Night::Quarterly {
        prefs.pm25_night_minutes = m;
    }
    prefs.pm25_night = night;
    prefs.pm25_night_last = night;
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

/// The lines of a PM2.5 page, or `None` for other pages. `status` is the
/// note under the sensor switch. Taps do not need it and pass an empty one.
pub fn list(
    page: Page,
    prefs: &Preferences,
    can_pm25: bool,
    status: (String, Color32),
) -> Option<List<'static, Action>> {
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
            items.push(switch(
                Key::EnablePm25,
                prefs.pm25_enabled,
                can_pm25 || prefs.pm25_enabled,
                Action::Sensor,
            ));
            let (text, color) = status;
            items.push(Item::still(Line::Note { text, color }));
            let night = measuring(prefs);
            items.push(switch(Key::Pm25MeasureAtNight, night, true, Action::Night));
            if night {
                let value = name(interval(prefs), prefs.pm25_night_minutes, locale);
                items.push(link(Key::Pm25NightInterval, value, Action::OpenInterval));
            }
            let (from, to) = window(prefs);
            let value = format!("{} - {}", clock(from), clock(to));
            items.push(link(Key::AtNight, value, Action::OpenWindow));
        }
        Page::Pm25Window => {
            items.push(switch(
                Key::Pm25ScreenNight,
                !prefs.pm25_own_night,
                true,
                Action::OwnWindow,
            ));
            if prefs.pm25_own_night {
                items.push(link(
                    Key::NightFrom,
                    clock(prefs.pm25_from),
                    Action::Edit { from: true },
                ));
                items.push(link(
                    Key::NightUntil,
                    clock(prefs.pm25_to),
                    Action::Edit { from: false },
                ));
            } else {
                let value = format!("{} - {}", clock(prefs.from), clock(prefs.to));
                items.push(link(Key::AutoScreenOff, value, Action::ScreenNight));
                if !prefs.night {
                    items.push(Item::still(Line::Note {
                        text: locale.text(Key::Pm25ScreenNightOff).into(),
                        color: MUTED,
                    }));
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
mod tests {
    use super::*;
    use crate::input::touch::Pointer;
    use crate::nav::{Navigation, Page};

    fn tap(nav: &mut Navigation, x: f32, y: f32) {
        for down in [true, false] {
            nav.input(Pointer::button(x, y, down));
        }
    }

    #[test]
    fn profile_names_match_the_station() {
        let names: Vec<_> = [Night::Continuous, Night::Quarterly, Night::Paused]
            .iter()
            .map(|n| serde_json::to_string(n).unwrap())
            .collect();
        assert_eq!(names, [r#""continuous""#, r#""quarterly""#, r#""paused""#]);
        let read = |s: &str| serde_json::from_str::<Night>(s).unwrap();
        assert_eq!(read(r#""paused""#), Night::Paused);
        assert_eq!(read(r#""hourly""#), Night::Continuous);
    }

    #[test]
    fn the_switch_pauses_and_restores_the_chosen_interval() {
        let mut nav = Navigation::default();
        nav.page = Page::Pm25;
        let p = |nav: &Navigation| nav.screen.prefs;
        assert!(measuring(&p(&nav)));
        // The interval row opens its own page.
        tap(&mut nav, 360., crate::settings::row(3).center().y);
        assert_eq!(nav.page, Page::Pm25Interval);
        tap(&mut nav, 360., crate::settings::row(2).center().y);
        assert_eq!(p(&nav).pm25_night, Night::Quarterly);
        assert_eq!(p(&nav).pm25_night_minutes, 30);
        assert!(chosen(&p(&nav), 2) && !chosen(&p(&nav), 1));
        tap(&mut nav, 60., 60.);
        assert_eq!(nav.page, Page::Pm25);
        tap(&mut nav, 600., crate::settings::row(2).center().y);
        assert_eq!(p(&nav).pm25_night, Night::Paused);
        // While paused the window row moves up into the interval's place.
        let lines = list(Page::Pm25, &p(&nav), true, (String::new(), MUTED)).unwrap();
        assert_eq!(lines.items.len(), 4);
        assert_eq!(lines.items[3].action, Some(Action::OpenWindow));
        tap(&mut nav, 360., crate::settings::row(3).center().y);
        assert_eq!(nav.page, Page::Pm25Window);
        tap(&mut nav, 60., 60.);
        assert_eq!(nav.page, Page::Pm25);
        tap(&mut nav, 600., crate::settings::row(2).center().y);
        assert_eq!(p(&nav).pm25_night, Night::Quarterly);
        assert_eq!(p(&nav).pm25_night_minutes, 30);
        assert_eq!(name(Night::Quarterly, 30, Locale::Ru), "Раз в 30 минут");
        assert_eq!(name(Night::Quarterly, 7, Locale::En), "Every 15 minutes");
    }

    #[test]
    fn own_window_uses_the_night_time_picker() {
        let mut nav = Navigation::default();
        nav.page = Page::Pm25Window;
        let p = |nav: &Navigation| nav.screen.prefs;
        assert_eq!(window(&p(&nav)), (1380, 420));
        // The time rows are hidden while the screen's window is used.
        tap(&mut nav, 360., crate::settings::row(2).center().y);
        assert_eq!(nav.page, Page::Pm25Window);
        tap(&mut nav, 600., crate::settings::row(0).center().y);
        assert!(p(&nav).pm25_own_night);
        tap(&mut nav, 360., crate::settings::row(2).center().y);
        assert_eq!(nav.page, Page::Pm25Time(false));
        // Back leaves the value unchanged.
        tap(&mut nav, 60., 60.);
        assert_eq!(nav.page, Page::Pm25Window);
        tap(&mut nav, 360., crate::settings::row(1).center().y);
        assert_eq!(nav.page, Page::Pm25Time(true));
        nav.datetime.begin_night(90);
        tap(&mut nav, 660., 60.);
        assert_eq!(nav.page, Page::Pm25Window);
        assert_eq!((p(&nav).pm25_from, p(&nav).pm25_to), (90, 420));
        assert_eq!((p(&nav).from, p(&nav).to), (1380, 420), "screen untouched");
        assert_eq!(window(&p(&nav)), (90, 420));
        tap(&mut nav, 600., crate::settings::row(0).center().y);
        assert_eq!(window(&p(&nav)), (1380, 420));
        // The screen's window opens from here and Back returns here.
        tap(&mut nav, 360., crate::settings::row(1).center().y);
        assert_eq!(nav.page, Page::Night);
        tap(&mut nav, 60., 60.);
        assert_eq!(nav.page, Page::Pm25Window);
    }

    #[test]
    fn a_profile_paused_before_the_switch_resumes_continuously() {
        let mut prefs = Preferences::default();
        prefs.pm25_night = Night::Paused;
        assert_eq!(interval(&prefs), Night::Continuous);
        toggle(&mut prefs);
        assert_eq!(prefs.pm25_night, Night::Continuous);
        assert!(chosen(&prefs, 0));
    }
}
