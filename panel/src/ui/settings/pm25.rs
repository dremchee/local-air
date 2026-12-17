//! What the PM2.5 fan does in the screen's night window. The station applies
//! the schedule with the same guarded power-off as a user stop.
use crate::locale::Key;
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

pub fn name(night: Night) -> Key {
    match night {
        Night::Continuous => Key::Pm25NightContinuous,
        Night::Quarterly => Key::Pm25NightQuarterly,
        Night::Paused => Key::Pm25NightPaused,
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
    }
}
