//! The last collector snapshot and what the screens derive from it.
use super::{
    measurements::{self, Measurement},
    progress::{ResetSensor, SensorReset, Startup},
    App,
};
use crate::{
    history::Indices,
    locale::Key,
    nav::Page,
    offset::{calibration::Service, View},
    screen::Mode,
    system::Power,
    Result, SENSORS,
};
use air_sensors::state::StationState;
use serde_json::Value;

#[derive(Default)]
pub struct Station {
    /// Readings in card order, with the current offsets and units.
    pub(crate) values: [Measurement; SENSORS.len()],
    /// The same readings as the collector sent them.
    pub(crate) originals: [Option<f64>; SENSORS.len()],
    pub(crate) now_ms: i64,
    pub(crate) simulated: bool,
    pub(crate) history_day_offset: bool,
    pub(crate) history_day_starts: bool,
    pub(crate) history_display: bool,
    pub(crate) sensor_resets: [Option<SensorReset>; 2],
    pub(crate) tvoc_startup: Option<Startup>,
}

impl App {
    /// The sensors in card order, each with its value as the display writes
    /// it and the unit.
    pub fn readings(&self) -> impl Iterator<Item = (crate::Sensor, Option<&str>, &str)> {
        let prefs = &self.screen.prefs;
        crate::SENSORS
            .iter()
            .zip(&self.station.values)
            .map(move |(&sensor, reading)| {
                let value = reading.value.map(|_| reading.display.as_str());
                let unit = prefs.units.localized_label(sensor, prefs.locale);
                (sensor, value, unit)
            })
    }

    /// Compare the visible timers on all five cards. The collector already subtracts time
    /// since the last sample, including when the wall clock is unavailable.
    pub fn countdown_changed(&self, state: &Value) -> bool {
        StationState::decode(state).is_ok_and(|state| self.countdown_changed_state(&state))
    }

    pub fn countdown_changed_state(&self, state: &StationState) -> bool {
        if self.screen.mode != Mode::Active || self.power != Power::Closed {
            return false;
        }
        if self.navigation.page == Page::Offset(View::ResetTvoc) {
            return self.station.tvoc_startup != Startup::from_state(state);
        }
        if self.navigation.page != Page::Sensors {
            return false;
        }
        let seconds = |ms: u64| ms.div_ceil(1000);
        SENSORS.iter().enumerate().any(|(i, &sensor)| {
            self.station.values[i].remaining_ms.map(seconds)
                != Measurement::remaining(sensor.key(), state.sensors.get(sensor)).map(seconds)
        })
    }

    pub fn observe(&mut self, s: &Value) -> Result<()> {
        #[cfg(feature = "reset-sim")]
        {
            self.sensors.reset_demo = None;
        }
        self.observe_state(&StationState::decode(s)?);
        Ok(())
    }

    pub fn observe_state(&mut self, s: &StationState) {
        // A regular snapshot never authorizes interactive simulation, even
        // when replaying a scripted reset with a confirmation on screen.
        #[cfg(feature = "reset-sim")]
        {
            self.sensors.reset_demo = None;
        }
        self.station.values = measurements::decode_state(s);
        self.editors.offset.co2 = s.co2_service.as_ref().map(Service::from_report);
        self.about.observe(s);
        let had_summary = self.has_summary();
        self.forecast_update(s);
        self.update_time_sync(s.time_sync.as_deref(), s.time_sync_error.as_deref());
        self.editors.datetime.update_rtc(s.rtc_saved);
        self.station.sensor_resets = [None; 2];
        if s.reset_replay() {
            for sensor in ResetSensor::ALL {
                let i = sensor.measurement_index();
                let reset = match sensor {
                    ResetSensor::Co2 => &s.co2_reset,
                    ResetSensor::Tvoc => &s.tvoc_reset,
                }
                .as_ref()
                .map(|report| SensorReset::from_report(report, sensor));
                if reset.is_some_and(|reset| reset.initializing(&self.station.values[i])) {
                    self.station.values[i] = Measurement {
                        state: "initializing".into(),
                        remaining_ms: reset.and_then(SensorReset::remaining),
                        ..Default::default()
                    };
                }
                self.station.sensor_resets[sensor as usize] = reset;
            }
        }
        self.station.tvoc_startup = Startup::from_state(s);
        self.editors.offset.tvoc = s.tvoc_reset_run;
        self.editors.offset.tvoc_warming = self.station.tvoc_startup.is_some();
        self.sensors.tvoc.observe(&self.station.values[1]);
        self.sync_tvoc_warning();
        self.sensors.indices = Indices::read(s, &self.station.values);
        self.touch_home();
        self.station.originals = self.station.values.each_ref().map(|m| m.value);
        self.station.now_ms = s.now_ms;
        self.station.simulated = s.simulated();
        self.about.readings = measurements::Readings::new(s, &self.station.values);
        if self.sensors.tvoc.initializing {
            self.about.readings.states[1] = Some(Key::SensorResetRunning);
        }
        let display = !self.station.simulated && s.history_display;
        if display != self.station.history_display {
            self.clear_history();
            self.station.history_display = display;
        }
        self.station.history_day_offset = !self.station.simulated && s.history_day_offset;
        self.station.history_day_starts = !self.station.simulated && s.history_day_starts;
        if s.clock_available == Some(false) {
            self.sync_display_time(None);
            self.clear_history();
        } else {
            let screen = &mut self.screen;
            screen.clock_unavailable = false;
            // Demo packets carry elapsed sensor time plus a checked civil
            // clock. Keep now_ms relative for the indoor history cursor.
            let demo = self.forecast.demo_clock();
            screen.unix = demo.unwrap_or(self.station.now_ms / 1000) + screen.prefs.correction;
        }
        if had_summary {
            self.reconcile_summary();
        }
    }

    pub(crate) fn adjusted_value(&self, i: usize) -> Option<f64> {
        self.station.originals[i].map(|raw| self.about.readings.adjust(self, i, raw))
    }

    /// Apply the current switches, offsets and units to the last snapshot.
    pub(crate) fn refresh_readings(&mut self) {
        self.sync_pm25_card();
        for (i, sensor) in SENSORS.into_iter().enumerate() {
            if let Some(n) = self.adjusted_value(i) {
                let shown = &mut self.station.values[i];
                shown.value = Some(n);
                shown.display = self.screen.prefs.units.format(sensor, n);
            }
        }
    }

    // The local switch is immediate. Old snapshots may still be in flight
    // for several seconds, even after the worker has stopped the previous run.
    fn sync_pm25_card(&mut self) {
        let Some(state) = self
            .about
            .readings
            .pm25_override(self, self.station.values[0].state == "disabled")
        else {
            return;
        };
        if self.station.values[0].state != state {
            self.station.values[0] = Measurement {
                state: state.into(),
                ..Default::default()
            };
            self.station.originals[0] = None;
            self.touch_home();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wifi_driver::Link;
    use serde_json::json;
    use std::time::Duration;

    fn sample(value: f64) -> Value {
        json!({"version":1,"now_ms":1797340186700_i64,"sensors":{
            "pm25":{"status":"collecting","value":12},
            "co2":{"status":"collecting","value":value}}})
    }

    #[test]
    fn a_stale_sample_clears_the_shown_reading() {
        let mut app = App::co2();
        app.observe(&sample(750.)).unwrap();
        app.refresh_readings();
        assert_eq!(app.station.values[2].display, "750");
        app.observe(&json!({"version":1,"now_ms":0,"sensors":{
            "co2":{"status":"stale","value":750}}}))
            .unwrap();
        app.refresh_readings();
        assert_eq!(app.station.values[2].value, None);
        assert!(app.station.values[2].display.is_empty());
    }

    #[test]
    fn an_unsupported_packet_keeps_the_last_snapshot() {
        let mut app = App::co2();
        app.observe(&sample(750.)).unwrap();
        let revision = app.home_revision;
        assert!(app.observe(&json!({"version":2})).is_err());
        assert_eq!(app.station.values[2].value, Some(750.));
        assert_eq!(app.home_revision, revision);
    }

    #[test]
    fn only_changes_to_the_cached_cards_advance_the_home_revision() {
        let mut app = App::co2();
        let step = |app: &mut App, change: &dyn Fn(&mut App)| {
            let before = app.home_revision;
            change(app);
            app.home_revision != before
        };
        assert!(step(&mut app, &|app| app.observe(&sample(750.)).unwrap()));
        assert!(!step(&mut app, &|app| app.refresh_readings()));
        // Signal strength is drawn live. The quick menu shows a missing address.
        for (link, cached) in [
            (Link::Online(Some(1)), false),
            (Link::NoAddress, true),
            (Link::NoAddress, false),
            (Link::Offline, true),
        ] {
            assert_eq!(
                step(&mut app, &|app| {
                    app.set_link(link, Duration::ZERO);
                }),
                cached,
                "{link:?}"
            );
        }
    }
}
