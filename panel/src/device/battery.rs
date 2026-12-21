//! Decode the CGS1 battery driver without inferring an unplug from a failed read.
pub(super) fn capacity(value: &str) -> Option<u8> {
    value.trim().parse().ok().filter(|&n| n <= 100)
}

#[cfg(test)]
mod tests {
    use super::*;
    use air_display::system::Supply;
    use air_display::{
        app::preferences::Preferences,
        screen::{Mode, Screen},
    };
    use std::time::Duration;

    #[test]
    fn only_a_confirmed_supply_change_wakes_the_panel() {
        let mut screen = Screen::new(Preferences::default(), 300);
        let mut sample = |t, status| {
            let adapter = Supply::parse(status).map(Supply::external);
            screen.tick_with_supply(Duration::from_secs(t), 0, adapter);
            screen.mode
        };
        assert_eq!(sample(60, ""), Mode::Off);
        assert_eq!(sample(61, "Charging\n"), Mode::Off);
        assert_eq!(sample(62, "Unknown"), Mode::Off);
        assert_eq!(sample(63, "Full"), Mode::Off);
        assert_eq!(sample(64, "Not charging"), Mode::Off);
        assert_eq!(sample(65, "Discharging"), Mode::Active);
        assert_eq!(sample(125, ""), Mode::Off);
        assert_eq!(sample(126, "Discharging"), Mode::Off);
        assert_eq!(sample(127, "Charging"), Mode::Active);
    }

    #[test]
    fn missing_status_keeps_the_last_confirmed_idle_timeout() {
        for external in [true, false] {
            let mut s = Screen::new(Preferences::default(), 300);
            s.tick_with_supply(Duration::ZERO, 43200, Some(external));
            s.tick_with_supply(Duration::from_secs(300), 43500, None);
            assert_eq!(s.mode, if external { Mode::Saver } else { Mode::Off });
        }
    }

    #[test]
    fn invalid_capacity_is_not_full_or_empty() {
        for raw in ["", "-1", "101", "255", "unknown"] {
            assert_eq!(capacity(raw), None);
        }
        assert_eq!(capacity("100\n"), Some(100));
        assert_eq!(capacity("0"), Some(0));
    }
}
