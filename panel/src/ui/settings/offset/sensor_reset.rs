use crate::app::progress::{ResetSensor, SensorReset};
use crate::locale::Key;
use crate::ui::settings::{MUTED, SURFACE};
use crate::ui::widgets::fit_label;
use crate::ui::*;
use air_sensors::state::ResetPhase as Phase;

impl SensorReset {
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
        app: &App,
        p: &Painter,
        sensor: ResetSensor,
        reset: SensorReset,
    ) {
        let prefs = &app.screen.prefs;
        let locale = prefs.locale;
        let white = Color32::WHITE;
        let i = sensor.measurement_index();
        let current = &app.station.values[i];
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
