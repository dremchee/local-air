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
const CHOICES: [(Night, u16); 4] = [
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
            items.push(switch(
                Key::EnablePm25,
                prefs.pm25.enabled,
                can_pm25 || prefs.pm25.enabled,
                Action::Sensor,
            ));
            // The night settings mean nothing without the sensor.
            if prefs.pm25.enabled {
                let night = prefs.pm25.measuring_at_night();
                items.push(switch(Key::Pm25MeasureAtNight, night, true, Action::Night));
                if night {
                    let value = name(prefs.pm25.interval(), prefs.pm25.night_minutes, locale);
                    items.push(link(Key::Pm25NightInterval, value, Action::OpenInterval));
                }
                let (from, to) = prefs.pm25.window((prefs.from, prefs.to));
                let value = format!("{} - {}", clock(from), clock(to));
                items.push(link(Key::AtNight, value, Action::OpenWindow));
            }
            items.push(Item::still(Line::Blank));
        }
        Page::Pm25Window => {
            items.push(switch(
                Key::Pm25ScreenNight,
                !prefs.pm25.own_night,
                true,
                Action::OwnWindow,
            ));
            if prefs.pm25.own_night {
                items.push(link(
                    Key::NightFrom,
                    clock(prefs.pm25.from),
                    Action::Edit { from: true },
                ));
                items.push(link(
                    Key::NightUntil,
                    clock(prefs.pm25.to),
                    Action::Edit { from: false },
                ));
            } else {
                let value = format!("{} - {}", clock(prefs.from), clock(prefs.to));
                items.push(link(Key::AutoScreenOff, value, Action::ScreenNight));
                if !prefs.night {
                    items.push(Item::still(Line::Note {
                        text: locale.text(Key::Pm25ScreenNightOff).into(),
                        tone: Tone::Muted,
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
    use crate::{app::App, nav::Page};

    fn tap(nav: &mut App, x: f32, y: f32) {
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
    fn shared_settings_keep_the_flat_v1_profile_and_legacy_defaults() {
        use air_offsets::profile::pm25::request;
        let mut prefs = Preferences::default();
        prefs.pm25.set_enabled(false);
        prefs.pm25.set_enabled(true);
        prefs.pm25.choose_interval(Night::Quarterly, 30);
        prefs.pm25.own_night = true;
        prefs.pm25.toggle_night();
        let mut value = serde_json::to_value(prefs).unwrap();
        assert!(value.get("pm25").is_none());
        assert_eq!(value["pm25_enabled"], true);
        assert_eq!(value["pm25_run"], 1);
        assert_eq!(value["pm25_night"], "paused");
        assert_eq!(value["pm25_night_last"], "quarterly");
        assert_eq!(value["pm25_night_minutes"], 30);
        assert_eq!(value["pm25_own_night"], true);
        assert_eq!(value["pm25_from"], 1380);
        assert_eq!(value["pm25_to"], 420);
        assert_eq!(
            serde_json::from_value::<Preferences>(value.clone()).unwrap(),
            prefs
        );

        // Old profiles may omit the separate window endpoints and run number.
        for field in ["pm25_from", "pm25_to", "pm25_run"] {
            value.as_object_mut().unwrap().remove(field);
        }
        let old: Preferences = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(old.pm25.window((old.from, old.to)), (1380, 420));
        let run = request(Some(&serde_json::to_vec(&value).unwrap())).unwrap();
        assert_eq!(run.run, old.pm25.run);
        assert!(!run.active(Some(0)));
        assert!(run.active(None));
        value.as_object_mut().unwrap().remove("pm25_enabled");
        assert!(
            !serde_json::from_value::<Preferences>(value.clone())
                .unwrap()
                .pm25
                .enabled
        );
        assert!(request(Some(&serde_json::to_vec(&value).unwrap())).is_none());
    }

    #[test]
    fn the_switch_pauses_and_restores_the_chosen_interval() {
        let mut nav = App::default();
        nav.navigation.page = Page::Pm25;
        let p = |nav: &App| nav.screen.prefs;
        assert!(p(&nav).pm25.measuring_at_night());
        // The interval row opens its own page.
        tap(&mut nav, 360., crate::settings::row(2).center().y);
        assert_eq!(nav.navigation.page, Page::Pm25Interval);
        tap(&mut nav, 360., crate::settings::row(2).center().y);
        assert_eq!(p(&nav).pm25.night, Night::Quarterly);
        assert_eq!(p(&nav).pm25.night_minutes, 30);
        assert!(chosen(&p(&nav), 2) && !chosen(&p(&nav), 1));
        tap(&mut nav, 60., 60.);
        assert_eq!(nav.navigation.page, Page::Pm25);
        tap(&mut nav, 600., crate::settings::row(1).center().y);
        assert_eq!(p(&nav).pm25.night, Night::Paused);
        // While paused the window row moves up into the interval's place.
        let lines = list(Page::Pm25, &p(&nav), true).unwrap();
        assert_eq!(lines.items.len(), 4);
        assert_eq!(lines.items[2].action, Some(Action::OpenWindow));
        tap(&mut nav, 360., crate::settings::row(2).center().y);
        assert_eq!(nav.navigation.page, Page::Pm25Window);
        tap(&mut nav, 60., 60.);
        assert_eq!(nav.navigation.page, Page::Pm25);
        tap(&mut nav, 600., crate::settings::row(1).center().y);
        assert_eq!(p(&nav).pm25.night, Night::Quarterly);
        assert_eq!(p(&nav).pm25.night_minutes, 30);
        assert_eq!(name(Night::Quarterly, 30, Locale::Ru), "Раз в 30 минут");
        assert_eq!(name(Night::Quarterly, 7, Locale::En), "Every 15 minutes");
    }

    #[test]
    fn a_disabled_sensor_hides_the_night_settings() {
        let mut prefs = Preferences::default();
        prefs.pm25.choose_interval(Night::Quarterly, 30);
        prefs.pm25.set_enabled(false);
        let lines = list(Page::Pm25, &prefs, true).unwrap();
        assert_eq!(lines.items.len(), 2);
        assert_eq!(lines.items[0].action, Some(Action::Sensor));
        // The saved choice returns with the sensor.
        prefs.pm25.set_enabled(true);
        assert_eq!(list(Page::Pm25, &prefs, true).unwrap().items.len(), 5);
        assert!(chosen(&prefs, 2));
    }

    #[test]
    fn own_window_uses_the_night_time_picker() {
        let mut nav = App::default();
        nav.navigation.page = Page::Pm25Window;
        let p = |nav: &App| nav.screen.prefs;
        assert_eq!(p(&nav).pm25.window((p(&nav).from, p(&nav).to)), (1380, 420));
        // The time rows are hidden while the screen's window is used.
        tap(&mut nav, 360., crate::settings::row(2).center().y);
        assert_eq!(nav.navigation.page, Page::Pm25Window);
        tap(&mut nav, 600., crate::settings::row(0).center().y);
        assert!(p(&nav).pm25.own_night);
        tap(&mut nav, 360., crate::settings::row(2).center().y);
        assert_eq!(nav.navigation.page, Page::Pm25Time(false));
        // Back leaves the value unchanged.
        tap(&mut nav, 60., 60.);
        assert_eq!(nav.navigation.page, Page::Pm25Window);
        tap(&mut nav, 360., crate::settings::row(1).center().y);
        assert_eq!(nav.navigation.page, Page::Pm25Time(true));
        nav.editors.datetime.begin_night(90);
        tap(&mut nav, 660., 60.);
        assert_eq!(nav.navigation.page, Page::Pm25Window);
        assert_eq!((p(&nav).pm25.from, p(&nav).pm25.to), (90, 420));
        assert_eq!((p(&nav).from, p(&nav).to), (1380, 420), "screen untouched");
        assert_eq!(p(&nav).pm25.window((p(&nav).from, p(&nav).to)), (90, 420));
        tap(&mut nav, 600., crate::settings::row(0).center().y);
        assert_eq!(p(&nav).pm25.window((p(&nav).from, p(&nav).to)), (1380, 420));
        // The screen's window opens from here and Back returns here.
        tap(&mut nav, 360., crate::settings::row(1).center().y);
        assert_eq!(nav.navigation.page, Page::Night);
        tap(&mut nav, 60., 60.);
        assert_eq!(nav.navigation.page, Page::Pm25Window);
    }

    #[test]
    fn a_profile_paused_before_the_switch_resumes_continuously() {
        let mut prefs = Preferences::default();
        prefs.pm25.night = Night::Paused;
        assert_eq!(prefs.pm25.interval(), Night::Continuous);
        prefs.pm25.toggle_night();
        assert_eq!(prefs.pm25.night, Night::Continuous);
        assert!(chosen(&prefs, 0));
    }
}
