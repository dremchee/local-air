use crate::{locale::Key, Result, KEYS};
use serde_json::Value;
#[derive(Clone, Debug, Default)]
pub struct Measurement {
    pub value: Option<f64>,
    pub display: String,
    pub state: String,
    pub(crate) remaining_ms: Option<u64>,
}

/// The LCD and web overview use the same station frame and current display preferences.
/// No per-frame string copies or JSON allocation for the web server.
#[derive(Default)]
pub(crate) struct Readings {
    pub values: [Option<f64>; KEYS.len()],
    pub states: [Option<Key>; KEYS.len()],
    offsets_applied: bool,
    pm25_run: Option<u64>,
    pm25_paused: bool,
    simulated: bool,
}

impl Readings {
    pub fn new(snapshot: &Value, values: &[Measurement; KEYS.len()]) -> Self {
        let pm = &snapshot["sensors"]["pm25"];
        Self {
            values: values.each_ref().map(|m| m.value),
            states: values.each_ref().map(|m| Some(m.message())),
            offsets_applied: snapshot["offsets_applied"] == true,
            pm25_run: pm["pm25_run"].as_u64(),
            pm25_paused: pm["pm25_paused"] == true,
            simulated: snapshot["simulated"] == true,
        }
    }

    pub fn adjust(&self, nav: &crate::nav::Navigation, i: usize, raw: f64) -> f64 {
        if self.offsets_applied {
            raw
        } else {
            nav.screen.prefs.offsets.apply(i, raw)
        }
    }

    pub fn paused(&self, nav: &crate::nav::Navigation) -> bool {
        self.pm25_paused && self.pm25_run == Some(nav.screen.prefs.pm25.run)
    }

    pub fn pm25_override(
        &self,
        nav: &crate::nav::Navigation,
        disabled: bool,
    ) -> Option<&'static str> {
        if self.simulated || !nav.can_pm25 || nav.screen.save_error {
            return None;
        }
        let prefs = &nav.screen.prefs;
        if !prefs.pm25.enabled {
            Some("disabled")
        } else if disabled && !self.paused(nav)
            || self.pm25_run.is_some_and(|run| run != prefs.pm25.run)
        {
            Some("preparing")
        } else {
            None
        }
    }
}

pub(crate) fn countdown(ms: u64) -> String {
    let seconds = ms.div_ceil(1000);
    let minutes = seconds / 60 % 60;
    let hours = seconds / 3600;
    let seconds = seconds % 60;
    if hours == 0 {
        format!("{minutes:02}:{seconds:02}")
    } else {
        format!("{hours:02}:{minutes:02}:{seconds:02}")
    }
}

impl Measurement {
    pub(crate) fn remaining(key: &str, input: &Value) -> Option<u64> {
        // Preparing may also describe the ordinary wait for the next sample.
        match input["status"].as_str()? {
            "initializing" => (),
            "preparing" if key == "tvoc" => (),
            _ => return None,
        }
        input["remaining_ms"]
            .as_u64()
            .filter(|ms| (1..=4 * 3_600_000).contains(ms))
    }
    pub(crate) fn card_message(&self, locale: crate::locale::Locale, grade: Key) -> String {
        if let Some(ms) = self.remaining_ms {
            format!("{}  {}", locale.text(grade), countdown(ms))
        } else {
            locale.text(grade).into()
        }
    }

    pub fn message(&self) -> Key {
        match self.state.as_str() {
            "collecting" => Key::Measuring,
            // No sample from the station yet, as right after boot.
            "preparing" | "" => Key::Preparing,
            "initializing" => Key::SensorResetRunning,
            "disabled" => Key::Disabled,
            "stale" => Key::NoData,
            _ => Key::Error,
        }
    }
}

/// SnowApp passes a float to QString::number. Widen it before scaling so
/// decimal ties round away from zero without rounding a nearby f32 into a tie.
pub(crate) fn sensor_text(value: f32, places: usize) -> String {
    let value = if value == 0. { 0. } else { f64::from(value) };
    let scale = 10_f64.powi(places as i32);
    let rounded = (value * scale).round() / scale;
    format!("{rounded:.places$}")
}

pub fn reading(key: &str, input: &Value) -> Measurement {
    let mut state = input["status"].as_str().unwrap_or("abnormal");
    let mut display = String::new();
    let mut value = None;
    if state == "collecting" {
        if let Some(n) = input["value"]
            .as_f64()
            .filter(|n| n.is_finite() && n.abs() < 99999.)
        {
            let places = usize::from(matches!(key, "temperature" | "humidity"));
            display = sensor_text(n as f32, places);
            if display.len() > 5 {
                state = "abnormal";
                display.clear();
            } else {
                value = Some(n);
            }
        } else {
            state = "abnormal"
        }
    }
    Measurement {
        value,
        display,
        state: state.into(),
        remaining_ms: Measurement::remaining(key, input),
    }
}

pub fn decode(state: &Value) -> Result<[Measurement; 5]> {
    if state["version"] != 1 || !state["sensors"].is_object() {
        return Err("expected /v1/state JSON".into());
    }
    // The clock shown on the LCD comes from the panel's own time source.
    state["now_ms"].as_i64().ok_or("missing now_ms")?;
    Ok(KEYS.map(|key| reading(key, &state["sensors"][key])))
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn no_sample_yet_is_a_warmup_not_an_error() {
        assert_eq!(Measurement::default().message(), Key::Preparing);
        assert_eq!(
            reading("co2", &json!({"status":"abnormal"})).message(),
            Key::Error
        );
    }
    #[test]
    fn countdown_is_only_for_a_reported_warmup_and_never_a_reading() {
        use crate::locale::Locale;
        let mut sample = json!({"status":"preparing","remaining_ms":61_001,"value":10});
        let warm = reading("tvoc", &sample);
        assert!(warm.value.is_none() && warm.display.is_empty());
        assert_eq!(
            warm.card_message(Locale::Ru, Key::SensorResetRunning),
            "Инициализация датчика  01:02"
        );
        assert_eq!(reading("humidity", &sample).remaining_ms, None);
        sample["status"] = json!("initializing");
        sample["remaining_ms"] = json!(14_400_000);
        let init = reading("tvoc", &sample);
        for locale in Locale::ALL {
            assert_ne!(locale.text(init.message()), locale.text(warm.message()));
            assert!(init
                .card_message(locale, init.message())
                .ends_with("04:00:00"));
        }
        for state in ["collecting", "stale", "abnormal", "disabled"] {
            sample["status"] = json!(state);
            assert_eq!(reading("tvoc", &sample).remaining_ms, None);
        }
        sample["status"] = json!("initializing");
        for bad in [
            json!(0),
            json!(-1),
            json!(null),
            json!("5"),
            json!(14_400_001),
        ] {
            sample["remaining_ms"] = bad;
            assert_eq!(reading("tvoc", &sample).remaining_ms, None);
        }
    }
    #[test]
    fn masks_unready_or_invalid_samples() {
        for status in ["disabled", "abnormal", "stale", "initializing", "preparing"] {
            let r = reading("tvoc", &json!({"status":status,"value":111.0}));
            assert!(r.display.is_empty());
            assert_eq!(r.state.as_str(), status);
        }
        for n in [json!(null), json!(99999), json!("123")] {
            assert_eq!(
                reading("co2", &json!({"status":"collecting","value":n}))
                    .state
                    .as_str(),
                "abnormal"
            );
        }
    }
    #[test]
    fn formats_values_for_the_sensor_cards() {
        for (key, n, expected) in [
            ("co2", 861.0, "861"),
            ("co2", 800.5, "801"),
            ("temperature", -2.25, "-2.3"),
            ("temperature", 23.31, "23.3"),
            ("humidity", 33.2, "33.2"),
            ("tvoc", 299.86664, "300"),
        ] {
            assert_eq!(
                reading(key, &json!({"status":"collecting","value":n}))
                    .display
                    .as_str(),
                expected
            );
        }
    }
}
