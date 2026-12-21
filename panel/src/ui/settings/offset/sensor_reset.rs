use crate::locale::Key;
use crate::settings::{MUTED, SURFACE};
use crate::ui::widgets::fit_label;
use crate::ui::*;

#[derive(Clone, Copy)]
pub(in crate::ui) enum ResetSensor {
    Co2,
    Tvoc,
}

impl ResetSensor {
    pub(in crate::ui) const ALL: [Self; 2] = [Self::Co2, Self::Tvoc];

    pub(in crate::ui) fn measurement_index(self) -> usize {
        let sensor = match self {
            Self::Co2 => crate::Sensor::Co2,
            Self::Tvoc => crate::Sensor::Tvoc,
        };
        crate::SENSORS
            .iter()
            .position(|&s| s == sensor)
            .unwrap_or_default()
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
    pub(in crate::ui) fn parse(state: &Value, sensor: ResetSensor) -> Option<Self> {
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

    fn progress(self, sensor: ResetSensor) -> f32 {
        1. - self.remaining_ms as f32 / sensor.duration_ms() as f32
    }

    fn result(self) -> (Key, Color32) {
        let error_ink = color::ERROR_TEXT;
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
    pub(super) fn sensor_reset_simulation(
        &self,
        p: &Painter,
        sensor: ResetSensor,
        reset: SensorReset,
    ) {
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
            SURFACE,
        );
        let (heading, detail) = if reset.initializing(current) {
            let track = Rect::from_min_size(pos2(60., 357.), vec2(600., 7.));
            p.rect_filled(track, 3.5, color::PROGRESS_TRACK);
            let filled = track.width() * reset.progress(sensor);
            if filled >= 1. {
                let progress = Rect::from_min_size(track.min, vec2(filled, track.height()));
                p.rect_filled(progress, 3.5, ACCENT);
            }
            (Key::SensorResetTimeLeft, reset.countdown())
        } else {
            let detail = match current.value {
                Some(value) => format!(
                    "{} {}",
                    prefs.units.format(SENSORS[i], value),
                    prefs.units.localized_label(SENSORS[i], locale)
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
        typography::BODY
            .layout(p, locale.text(result), 600., ink)
            .paint(p, pos2(60., 487.));
    }
}

#[cfg(test)]
mod tests;
