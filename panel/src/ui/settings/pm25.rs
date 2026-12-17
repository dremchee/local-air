//! What the PM2.5 fan does in the screen's night window. The station applies
//! the schedule with the same guarded power-off as a user stop.
use crate::locale::{Key, Locale};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Night {
    /// Off for the whole window.
    Paused,
    /// About 90 s around each quarter hour, so the history keeps a value.
    Quarterly,
    /// Unknown names read as continuous measuring.
    #[default]
    #[serde(other)]
    Continuous,
}

pub const NIGHTS: [Night; 3] = [Night::Continuous, Night::Quarterly, Night::Paused];

/// Run intervals in minutes. A tap on the chosen periodic row steps on.
pub const MINUTES: [u16; 3] = [15, 30, 60];

pub fn minutes(saved: u16) -> u16 {
    MINUTES
        .into_iter()
        .find(|&m| m == saved)
        .unwrap_or(MINUTES[0])
}

pub fn next_minutes(saved: u16) -> u16 {
    let i = MINUTES
        .iter()
        .position(|&m| m == minutes(saved))
        .unwrap_or(0);
    MINUTES[(i + 1) % MINUTES.len()]
}

pub fn name(night: Night, saved_minutes: u16, locale: Locale) -> String {
    match night {
        Night::Continuous => locale.text(Key::Pm25NightContinuous).into(),
        Night::Quarterly => locale
            .text(Key::Pm25NightQuarterly)
            .replace("{n}", &minutes(saved_minutes).to_string()),
        Night::Paused => locale.text(Key::Pm25NightPaused).into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::touch::Pointer;
    use crate::nav::{Navigation, Page};

    #[test]
    fn profile_names_match_the_station() {
        let names: Vec<_> = NIGHTS
            .iter()
            .map(|n| serde_json::to_string(n).unwrap())
            .collect();
        assert_eq!(names, [r#""continuous""#, r#""quarterly""#, r#""paused""#]);
        let read = |s: &str| serde_json::from_str::<Night>(s).unwrap();
        assert_eq!(read(r#""paused""#), Night::Paused);
        assert_eq!(read(r#""hourly""#), Night::Continuous);
    }

    #[test]
    fn rows_below_the_window_choose_the_schedule() {
        let mut nav = Navigation::default();
        nav.page = Page::Pm25;
        for (i, expected) in NIGHTS.into_iter().enumerate().rev() {
            let y = crate::settings::row(i + 3).center().y;
            for down in [true, false] {
                nav.input(Pointer::button(360., y, down));
            }
            assert_eq!(nav.screen.prefs.pm25_night, expected);
        }
        assert_eq!(nav.page, Page::Pm25);
        assert_eq!(nav.screen.prefs.pm25_night_minutes, 15);
        // Tapping the chosen periodic row steps through the intervals.
        let y = crate::settings::row(4).center().y;
        for expected in [15, 30, 60, 15] {
            for down in [true, false] {
                nav.input(Pointer::button(360., y, down));
            }
            assert_eq!(nav.screen.prefs.pm25_night, Night::Quarterly);
            assert_eq!(minutes(nav.screen.prefs.pm25_night_minutes), expected);
        }
        assert_eq!(name(Night::Quarterly, 30, Locale::Ru), "Раз в 30 минут");
        assert_eq!(name(Night::Quarterly, 7, Locale::En), "Every 15 minutes");
    }
}
