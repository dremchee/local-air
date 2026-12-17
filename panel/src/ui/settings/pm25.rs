//! What the PM2.5 fan does in the screen's night window. The station applies
//! the schedule with the same guarded power-off as a user stop. The page shows
//! a switch for measuring at night and an interval chosen on its own page.
use crate::locale::{Key, Locale};
use crate::screen::Preferences;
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

/// The window row follows the interval row, shown only while measuring.
pub fn window_row(prefs: &Preferences) -> usize {
    if measuring(prefs) {
        4
    } else {
        3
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
        assert_eq!(window_row(&p(&nav)), 3);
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
        tap(&mut nav, 360., crate::settings::row(1).center().y);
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
        tap(&mut nav, 360., crate::settings::row(2).center().y);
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
