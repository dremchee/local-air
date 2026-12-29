//! Only a known sensor or the complete dashboard and a fixed period can be requested.
//! The worker builds the station path from the same clock policy as the LCD.
use super::settings::Reply;
use crate::SENSORS;
use crate::{
    app::{history::Query, App},
    history::{Metric, Window},
    quality, Result, KEYS,
};
use serde_json::{json, Value};
use std::sync::Mutex;

type Fetch = fn(&str) -> Result<Value>;

#[derive(Default)]
pub(super) struct Source {
    current: Mutex<Option<(Query, Fetch)>>,
    reading: Mutex<()>,
}

impl Source {
    pub fn update(&self, app: &App, get: Fetch) {
        // Never block a frame on the web worker.
        if let Ok(mut current) = self.current.try_lock() {
            *current = (!app.screen.clock_unavailable).then(|| (app.archive_query(), get));
        }
    }

    pub fn load(&self, path: &str) -> Reply {
        let (period, key) = path
            .strip_prefix("/api/history/")
            .and_then(|s| s.split_once('/'))
            .ok_or(404u16)?;
        let window = match period {
            "24h" => Window::Day,
            "30d" => Window::Month,
            _ => return Err(404),
        };
        let sensor = KEYS.iter().position(|k| *k == key);
        if key != "all" && sensor.is_none() {
            return Err(404);
        }
        let _slot = self.reading.try_lock().map_err(|_| 503u16)?;
        let (query, get) = self.current.lock().map_err(|_| 503u16)?.ok_or(503u16)?;
        let data = get(&query.history_path(window)).map_err(|_| 503u16)?;
        if data["history_pending"] == true {
            return Ok(json!({"pending":true}));
        }
        // All overview charts must share a single station read and clock snapshot.
        if let Some(index) = sensor {
            return Self::render(&query, &data, window, index);
        }
        let mut charts = Vec::with_capacity(KEYS.len());
        for index in 0..KEYS.len() {
            let chart = Self::render(&query, &data, window, index)?;
            if chart["pending"] == true {
                return Ok(chart);
            }
            charts.push(chart);
        }
        let mut result = json!({});
        result["charts"] = Value::Array(charts);
        Ok(result)
    }

    fn render(query: &Query, data: &Value, window: Window, sensor: usize) -> Reply {
        let key = KEYS[sensor];
        let series = query
            .series(data, window, Metric::Sensor(SENSORS[sensor]))
            .map_err(|_| 503u16)?;
        if series.loaded_ms.div_euclid(Window::Day.step())
            != query.now_ms.div_euclid(Window::Day.step())
        {
            return Ok(json!({"pending":true}));
        }
        let p = &query.prefs;
        let (units, locale) = (p.units, p.locale);
        let convert = |n| units.convert(SENSORS[sensor], n);
        let bounds = series.bounds.map(|b| (convert(b.min), convert(b.max)));
        let point = |n| {
            let (lo, hi) = bounds.expect("a present slot has bounds");
            let ratio = if lo == hi {
                1.
            } else {
                ((convert(n) - lo) / (hi - lo)).clamp(0., 1.)
            };
            let [r, g, b, _] = quality::grade(key, n, units.china).0.to_array();
            json!([
                units.format(SENSORS[sensor], n),
                (ratio * 1000.).round() as u16,
                format!("#{r:02x}{g:02x}{b:02x}")
            ])
        };
        let slots: Vec<_> = series
            .slots
            .iter()
            .enumerate()
            .map(|(i, slot)| {
                let t = series.label_time(i, p, false);
                let date = locale.date(t, true);
                let (label, tick) = if window == Window::Month {
                    (date, locale.date(t, false))
                } else {
                    let time = p.clock.localized_time(locale, t.hour(), t.minute());
                    let mut label = format!("{date} · {time}");
                    if p.clock.repeated(t) {
                        label.push(' ');
                        label.push_str(&crate::datetime::gmt(t.offset().whole_minutes()));
                    }
                    (label, time)
                };
                let mut row = vec![json!(label), json!(tick)];
                if let Some(range) = slot {
                    row.push(point(range.max));
                    if window == Window::Month {
                        row.push(point(range.min));
                    }
                }
                Value::Array(row)
            })
            .collect();
        Ok(
            json!({"window":window.name(), "sensor":key, "unit":units.localized_label(SENSORS[sensor],locale),
            "slots":slots, "next_ms":Window::Day.step()-series.loaded_ms.rem_euclid(Window::Day.step())}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const NOW: i64 = 1_797_379_200_000;

    fn device() -> App {
        let mut app = App::co2();
        app.observe(&json!({"version":1,"now_ms":NOW,"history_display":true,
            "history_day_starts":true,"sensors":{}}))
            .unwrap();
        app
    }

    #[test]
    fn only_known_sensor_windows_reach_the_station() {
        let source = Source::default();
        let mut app = device();
        source.update(&app, |_| panic!("unexpected fetch"));
        for path in [
            "/api/history/7d/co2",
            "/api/history/24h/health",
            "/api/history/30d/co2?day_offset_s=1",
            "/api/history/24h/co2/extra",
        ] {
            assert_eq!(source.load(path), Err(404));
        }
        let _busy = source.reading.lock().unwrap();
        assert_eq!(source.load("/api/history/24h/co2"), Err(503));
        drop(_busy);
        app.screen.clock_unavailable = true;
        source.update(&app, |_| panic!("clock unavailable"));
        assert_eq!(source.load("/api/history/24h/co2"), Err(503));
    }

    #[test]
    fn overview_uses_one_snapshot_for_all_sensors() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static READS: AtomicUsize = AtomicUsize::new(0);
        let source = Source::default();
        source.update(&device(), |_| {
            READS.fetch_add(1, Ordering::Relaxed);
            let mut data = json!({"simulated":false,"now_ms":NOW,"step_ms":900000,
                "end_ms":NOW,"window":"24h","offsets_applied":true,"sensors":{}});
            for key in KEYS {
                data["sensors"][key] = json!(vec![20; 96]);
            }
            Ok(data)
        });
        let result = source.load("/api/history/24h/all").unwrap();
        assert_eq!(READS.load(Ordering::Relaxed), 1);
        for (index, key) in KEYS.iter().enumerate() {
            let chart = &result["charts"][index];
            assert_eq!(chart["sensor"], *key);
            assert_eq!(chart["slots"].as_array().unwrap().len(), 96);
            assert_eq!(chart["slots"][0][0], result["charts"][0]["slots"][0][0]);
        }
    }

    #[test]
    fn day_preserves_gaps_and_applies_display_units_once() {
        let source = Source::default();
        let mut app = device();
        app.screen.prefs.offsets.0[4].milli = 3000;
        app.screen.prefs.units.fahrenheit = true;
        source.update(&app, |path| {
            assert_eq!(path, "v1/history/display/24h");
            let mut values = vec![Value::Null; 96];
            values[1] = json!(20.);
            values[95] = json!(25.);
            Ok(json!({"simulated":false,"now_ms":NOW,"step_ms":900000,
                "end_ms":NOW,"window":"24h","offsets_applied":true,
                "sensors":{"temperature":values,"co2":"private"}}))
        });
        let result = source.load("/api/history/24h/temperature").unwrap();
        let slots = result["slots"].as_array().unwrap();
        assert_eq!(slots.len(), 96);
        assert_eq!(slots[0].as_array().unwrap().len(), 2);
        assert_eq!(slots[1][2][0], "68.0");
        assert_eq!(slots[95][2][0], "77.0");
        assert_eq!(slots[1][2][1], 0);
        assert_eq!(slots[95][2][1], 1000);
        assert!(!result.to_string().contains("private"));
        source.update(&app, |_| Ok(json!({"history_pending":true})));
        assert_eq!(
            source.load("/api/history/24h/temperature"),
            Ok(json!({"pending":true}))
        );
    }

    #[test]
    fn month_uses_the_same_calendar_and_extrema_as_the_lcd() {
        let source = Source::default();
        let mut app = device();
        app.screen.prefs.clock =
            crate::datetime::Clock::from_vendor("[datetime]\ntimezone=Europe/Amsterdam");
        source.update(&app, |path| {
            let days = path
                .strip_prefix("v1/history/display/30d?day_starts_s=")
                .unwrap();
            let starts: Vec<i64> = days.split(',').map(|s| s.parse().unwrap()).collect();
            let mut slots = vec![Value::Null; 30];
            slots[29] = json!({"min":450,"max":1240});
            Ok(json!({"simulated":false,"now_ms":NOW,"step_ms":null,
                "day_starts_s":starts,"start_ms":starts[0]*1000,"end_ms":starts[29]*1000,
                "window":"30d","offsets_applied":true,"sensors":{"co2":slots}}))
        });
        let result = source.load("/api/history/30d/co2").unwrap();
        let slots = result["slots"].as_array().unwrap();
        assert_eq!(slots.len(), 30);
        assert_eq!(slots[29][2][0], "1240");
        assert_eq!(slots[29][3][0], "450");
        assert_ne!(slots[29][2][2], slots[29][3][2]);
    }
}
