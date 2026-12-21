//! Only send formatted panel values and public, localized display bands.
use crate::SENSORS;
use crate::{app::measurements::Readings, app::App, locale::Key, quality, KEYS};
use serde_json::{json, Value};

impl Readings {
    pub(super) fn public(&self, nav: &App) -> Vec<Value> {
        let prefs = &nav.screen.prefs;
        let (locale, units) = (prefs.locale, prefs.units);
        KEYS.iter()
            .enumerate()
            .map(|(i, key)| {
                let mut state = self.states[i].unwrap_or(Key::Preparing);
                let mut value = self.values[i].map(|raw| self.adjust(nav, i, raw));
                if i == 0 {
                    if let Some(status) = self.pm25_override(nav, state == Key::Disabled) {
                        state = if status == "disabled" {
                            Key::Disabled
                        } else {
                            Key::Preparing
                        };
                        value = None;
                    } else if state == Key::Disabled && self.paused(nav) {
                        state = Key::Pm25NightPause;
                    }
                }
                let scale = quality::bands(key, units.china);
                let active = value.and_then(|n| scale.iter().position(|b| n <= b.0));
                let bands: Vec<_> = scale
                    .iter()
                    .map(|&(limit, rgb, label)| {
                        json!([
                            limit.is_finite().then(|| units.limit(SENSORS[i], limit)),
                            format!("#{rgb:06x}"),
                            locale.text(label)
                        ])
                    })
                    .collect();
                json!({
                    "display":value.map(|n| units.format(SENSORS[i], n)),
                    "unit":units.localized_label(SENSORS[i], locale),
                    "label":locale.text(active.map_or(state, |index| scale[index].2)),
                    "active":active, "bands":bands
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{locale::Locale, units::VocUnit, Preview};

    #[test]
    fn overview_uses_current_display_units_and_does_not_double_correct() {
        let mut ui = Preview::new().unwrap();
        let mut frame = json!({"version":1,"now_ms":10000,"sensors":{
            "co2":{"status":"collecting","value":1000,"raw":995},
            "temperature":{"status":"collecting","value":23,"raw":20},
            "tvoc":{"status":"collecting","value":128},
            "pm25":{"status":"collecting","value":20}
        }});
        ui.app.observe(&frame).unwrap();
        let nav = &mut ui.app;
        nav.screen.prefs.offsets.0[4].milli = 1000;
        nav.screen.prefs.units.fahrenheit = true;
        nav.screen.prefs.units.tvoc = VocUnit::Ppm;
        for locale in Locale::ALL {
            nav.screen.prefs.locale = locale;
            let data = nav.about.readings.public(nav);
            assert_eq!(data[4]["display"], "75.2");
            assert_eq!(data[4]["unit"], "°F");
            assert_eq!(data[4]["label"], locale.text(Key::Comfortable));
            assert_eq!(data[1]["display"], "0.128");
            assert_eq!(data[1]["unit"], "ppm");
            assert_eq!(data[2]["active"], 0);
            assert_eq!(data[2]["bands"][0][0], "1000");
            assert!(data[2]["bands"][3][0].is_null());
            assert_eq!(data[0]["label"], locale.text(Key::Moderate));
        }
        nav.screen.prefs.units.china = true;
        frame["offsets_applied"] = true.into();
        ui.app.observe(&frame).unwrap();
        let data = ui.app.about.readings.public(&ui.app);
        assert_eq!(data[0]["active"], 0);
        assert_eq!(data[4]["display"], "73.4");
    }

    #[test]
    fn old_or_unavailable_values_have_no_active_band() {
        let mut ui = Preview::new().unwrap();
        ui.app.sensors.can_pm25 = true;
        ui.app.screen.prefs.locale = Locale::En;
        ui.app
            .observe(&json!({"version":1,"now_ms":10000,"sensors":{
                "pm25":{"status":"collecting","pm25_run":1,"value":13},
                "co2":{"status":"stale","raw":700,"value":700},
                "tvoc":{"status":"preparing","remaining_ms":1200},
                "humidity":{"status":"abnormal","error":"private text"}
            }}))
            .unwrap();
        let nav = &mut ui.app;
        nav.screen.prefs.pm25.run = 2;
        let data = nav.about.readings.public(nav);
        for item in &data {
            assert!(item["display"].is_null() && item["active"].is_null());
            assert!(!item.to_string().contains("private text"));
        }
        assert_eq!(data[0]["label"], Locale::En.text(Key::Preparing));
        assert_eq!(data[1]["label"], Locale::En.text(Key::SensorResetRunning));
        assert_eq!(data[2]["label"], Locale::En.text(Key::NoData));
        nav.screen.prefs.pm25.enabled = false;
        assert_eq!(
            nav.about.readings.public(nav)[0]["label"],
            Locale::En.text(Key::Disabled)
        );
    }
}
