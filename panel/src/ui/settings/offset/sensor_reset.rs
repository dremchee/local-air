use crate::locale::Key;
use crate::settings::{MUTED, TILE};
use crate::ui::widgets::fit_label;
use crate::ui::*;

#[derive(Clone, Copy)]
pub(in crate::ui) enum Sensor {
    Co2,
    Tvoc,
}

impl Sensor {
    pub(in crate::ui) const ALL: [Self; 2] = [Self::Co2, Self::Tvoc];

    pub(in crate::ui) fn measurement_index(self) -> usize {
        match self {
            Self::Co2 => 2,
            Self::Tvoc => 1,
        }
    }

    fn duration_ms(self) -> u64 {
        match self {
            Self::Co2 => 5 * 60_000,
            Self::Tvoc => 4 * 3_600_000,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Idle,
    Confirm,
    Cancelled,
    Initializing,
    Failed,
    Finished,
}

#[derive(Clone, Copy)]
pub(in crate::ui) struct SensorReset {
    phase: Phase,
    remaining_ms: u64,
    error: Option<Key>,
}

impl SensorReset {
    pub(in crate::ui) fn parse(state: &Value, sensor: Sensor) -> Option<Self> {
        let phase = match state["phase"].as_str()? {
            "idle" => Phase::Idle,
            "confirm" => Phase::Confirm,
            "cancelled" => Phase::Cancelled,
            "initializing" => Phase::Initializing,
            "failed" => Phase::Failed,
            "finished" => Phase::Finished,
            _ => return None,
        };
        let remaining_ms = state["remaining_ms"].as_u64()?.min(sensor.duration_ms());
        let error = state["error"].as_str().map(|message| match message {
            "timeout" => Key::SensorResetTimedOut,
            "rejected" => Key::SensorResetRejected,
            "baseline_save" => Key::SensorResetBaselineError,
            _ => Key::SensorResetError,
        });
        Some(Self {
            phase,
            remaining_ms,
            error,
        })
    }

    pub(in crate::ui) fn initializing(self, current: &Measurement) -> bool {
        self.phase == Phase::Initializing
            || self.phase == Phase::Failed
                && (self.remaining_ms > 0 || current.state == "initializing")
    }

    pub(in crate::ui) fn remaining(self) -> Option<u64> {
        (self.remaining_ms > 0).then_some(self.remaining_ms)
    }

    fn countdown(self) -> String {
        crate::app::measurements::countdown(self.remaining_ms)
    }

    fn progress(self, sensor: Sensor) -> f32 {
        1. - self.remaining_ms as f32 / sensor.duration_ms() as f32
    }

    fn result(self) -> (Key, Color32) {
        let error_ink = Color32::from_rgb(255, 164, 151);
        if let Some(error) = self.error {
            return (error, error_ink);
        }
        let key = match self.phase {
            Phase::Idle => Key::SensorResetIdle,
            Phase::Confirm => Key::SensorResetConfirm,
            Phase::Cancelled => Key::SensorResetCancelled,
            Phase::Initializing => Key::SensorResetRunning,
            Phase::Failed => return (Key::SensorResetError, error_ink),
            Phase::Finished => Key::SensorResetFinished,
        };
        (key, Color32::WHITE)
    }
}

impl Egui {
    pub(super) fn sensor_reset_simulation(&self, p: &Painter, sensor: Sensor, reset: SensorReset) {
        let prefs = &self.nav.screen.prefs;
        let locale = prefs.locale;
        let white = Color32::WHITE;
        let i = sensor.measurement_index();
        let current = &self.values[i];
        fit_label(
            p,
            60.,
            143.,
            Align2::LEFT_CENTER,
            locale.text(Key::SensorResetSimulation),
            MUTED,
            600.,
        );

        p.rect_filled(
            Rect::from_min_size(pos2(30., 188.), vec2(660., 216.)),
            16.,
            TILE,
        );
        let (heading, detail) = if reset.initializing(current) {
            let track = Rect::from_min_size(pos2(60., 357.), vec2(600., 7.));
            p.rect_filled(track, 3.5, Color32::from_white_alpha(48));
            let filled = track.width() * reset.progress(sensor);
            if filled >= 1. {
                let progress = Rect::from_min_size(track.min, vec2(filled, track.height()));
                p.rect_filled(progress, 3.5, Color32::from_rgb(135, 155, 255));
            }
            (Key::SensorResetTimeLeft, reset.countdown())
        } else {
            let detail = match current.value {
                Some(value) => format!(
                    "{} {}",
                    prefs.units.format(i, value),
                    prefs.units.localized_label(i, locale)
                ),
                None => locale.text(current.message()).to_owned(),
            };
            (Key::SensorResetReading, detail)
        };
        fit_label(
            p,
            60.,
            233.,
            Align2::LEFT_CENTER,
            locale.text(heading),
            MUTED,
            600.,
        );
        p.text(
            pos2(60., 295.),
            Align2::LEFT_CENTER,
            &detail,
            widgets::fit_font(p, &detail, 52., 600.),
            white,
        );

        let (result, ink) = reset.result();
        fit_label(
            p,
            60.,
            455.,
            Align2::LEFT_CENTER,
            locale.text(Key::SensorResetStatus),
            MUTED,
            600.,
        );
        let message = p.layout(
            locale.text(result).into(),
            FontId::proportional(32.),
            ink,
            600.,
        );
        p.galley(pos2(60., 487.), message, ink);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{locale::Locale, offset::View, touch::Pointer};
    use serde_json::json;

    fn status(phase: &str, remaining_ms: u64, error: Option<&str>) -> Value {
        json!({"phase": phase, "remaining_ms": remaining_ms, "error": error})
    }

    fn snapshot(co2: Value, tvoc: Value) -> Value {
        json!({
            "version": 1,
            "now_ms": 1_800_000_000_000_i64,
            "simulated": true,
            "scenario": "reset",
            "sensors": {
                "co2": {"status": "collecting", "value": 750},
                "tvoc": {"status": "collecting", "value": 300}
            },
            "reset": {"co2": co2, "tvoc": tvoc}
        })
    }

    #[test]
    fn parses_every_phase_and_keeps_the_error_independent_of_the_timer() {
        for (phase, error, initializing, expected) in [
            ("idle", None, false, Key::SensorResetIdle),
            ("confirm", None, false, Key::SensorResetConfirm),
            ("cancelled", None, false, Key::SensorResetCancelled),
            ("initializing", None, true, Key::SensorResetRunning),
            ("failed", None, true, Key::SensorResetError),
            ("failed", Some("timeout"), true, Key::SensorResetTimedOut),
            ("failed", Some("rejected"), true, Key::SensorResetRejected),
            (
                "failed",
                Some("baseline_save"),
                true,
                Key::SensorResetBaselineError,
            ),
            (
                "finished",
                Some("other_error"),
                false,
                Key::SensorResetError,
            ),
            ("finished", None, false, Key::SensorResetFinished),
        ] {
            let reset = SensorReset::parse(&status(phase, 1, error), Sensor::Co2).unwrap();
            assert_eq!(
                reset.initializing(&Measurement::default()),
                initializing,
                "{phase} {error:?}"
            );
            assert_eq!(reset.result().0, expected);
        }
        for invalid in [
            json!({}),
            json!({"phase": "initializing"}),
            status("unknown", 0, None),
        ] {
            assert!(SensorReset::parse(&invalid, Sensor::Co2).is_none());
        }
    }

    #[test]
    fn countdown_rounds_up_and_each_progress_bar_uses_its_own_duration() {
        for (sensor, duration, start, halfway) in [
            (Sensor::Co2, 300_000, "05:00", "02:30"),
            (Sensor::Tvoc, 14_400_000, "04:00:00", "02:00:00"),
        ] {
            for (ms, label, progress) in [
                (duration + 1, start, 0.),
                (duration / 2, halfway, 0.5),
                (0, "00:00", 1.),
            ] {
                let reset = SensorReset::parse(&status("initializing", ms, None), sensor).unwrap();
                assert_eq!(reset.countdown(), label);
                assert_eq!(reset.progress(sensor), progress);
            }
            let reset = SensorReset::parse(&status("initializing", 1, None), sensor).unwrap();
            assert_eq!(reset.countdown(), "00:01");
            assert!(reset.progress(sensor) < 1.);
        }
    }

    #[test]
    fn masks_only_the_initializing_sensor_and_clears_state_outside_the_scenario() {
        let mut ui = Egui::new().unwrap();
        let mut state = snapshot(
            status("initializing", 250_000, None),
            status("idle", 0, None),
        );
        ui.update(&state).unwrap();
        assert!(ui.values[2].display.is_empty());
        assert_eq!(ui.originals[2], None);
        assert_eq!(ui.values[2].state, "initializing");
        assert_eq!(ui.values[1].value, Some(300.));

        for (simulated, scenario) in [(false, "reset"), (true, "default")] {
            state["simulated"] = json!(simulated);
            state["scenario"] = json!(scenario);
            ui.update(&state).unwrap();
            assert_eq!(ui.values[2].value, Some(750.));
            assert!(ui.sensor_resets.iter().all(Option::is_none));
        }
    }

    #[test]
    fn renders_progress_then_the_recovered_reading_with_the_same_timeout_message() {
        let mut ui = Egui::new().unwrap();
        ui.nav.page = Page::Offset(View::Reset);
        let prefs = ui.nav.screen.prefs;
        let tap = |ui: &mut Egui, x, y| {
            let pos = pos2(x, y);
            ui.nav.input(Pointer::Down(pos));
            ui.nav.input(Pointer::Up(pos))
        };
        assert!(tap(&mut ui, 300., 260.));
        assert_eq!(ui.nav.page, Page::Offset(View::ResetCo2));

        let mut pixels = vec![[0; 4]; SIDE * SIDE];
        let mut state = snapshot(
            status("failed", 150_000, Some("timeout")),
            status("idle", 0, None),
        );
        ui.update(&state).unwrap();
        ui.render(&mut pixels).unwrap();
        let during = pixels.clone();
        assert_eq!(ui.values[2].value, None);
        assert_ne!(during[360 * SIDE + 200], during[360 * SIDE + 500]);

        state["reset"]["co2"]["remaining_ms"] = json!(0);
        ui.update(&state).unwrap();
        ui.render(&mut pixels).unwrap();
        assert_eq!(ui.values[2].display, "750");
        assert_eq!(pixels[360 * SIDE + 200], pixels[360 * SIDE + 500]);
        assert_ne!(
            pixels[280 * SIDE..327 * SIDE],
            during[280 * SIDE..327 * SIDE]
        );
        assert_eq!(
            pixels[487 * SIDE..550 * SIDE],
            during[487 * SIDE..550 * SIDE]
        );

        state["reset"]["co2"] = status("finished", 0, None);
        ui.update(&state).unwrap();
        ui.render(&mut pixels).unwrap();
        assert_ne!(
            pixels[487 * SIDE..550 * SIDE],
            during[487 * SIDE..550 * SIDE]
        );
        assert!(!tap(&mut ui, 360., 500.));
        assert_eq!(ui.nav.screen.prefs, prefs);
        assert!(!ui.nav.reset_pending);
        assert!(tap(&mut ui, 60., 60.));
        assert_eq!(ui.nav.page, Page::Offset(View::Reset));
    }

    #[test]
    fn tvoc_baseline_error_renders_with_unavailable_reading_in_every_language() {
        let mut ui = Egui::new().unwrap();
        ui.nav.page = Page::Offset(View::ResetTvoc);
        let mut pixels = vec![[0; 4]; SIDE * SIDE];
        let mut state = snapshot(
            status("idle", 0, None),
            status("failed", 0, Some("baseline_save")),
        );
        state["sensors"]["tvoc"]["status"] = json!("initializing");
        ui.update(&state).unwrap();
        let reset = ui.sensor_resets[Sensor::Tvoc as usize].unwrap();
        assert!(reset.initializing(&ui.values[1]));
        assert_eq!(reset.countdown(), "00:00");
        for locale in Locale::ALL {
            ui.nav.screen.prefs.locale = locale;
            ui.render(&mut pixels).unwrap();
            assert_eq!(pixels[360 * SIDE + 650], [255, 155, 135, 255]);
            assert!(pixels[487 * SIDE..575 * SIDE]
                .iter()
                .any(|pixel| pixel[2] == 255 && pixel[1] == 164));
        }
        assert_eq!(ui.values[1].value, None);
        assert_eq!(ui.values[2].value, Some(750.));
    }
}
