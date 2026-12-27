//! Fresh-air calibration for both sensors and the S8 ABC switch. The panel only saves
//! the owner's request in the display profile. The station performs the
//! writes and reports `co2_service` in its state.
use super::View;
use crate::{
    app::App, input::geometry::Point, locale::Key, nav::Page, screen::Preferences, settings,
};
use air_sensors::state::Calibration;
pub(crate) use air_sensors::state::CalibrationPhase as Phase;
#[cfg(test)]
use serde_json::Value;

/// The station's report. None when the station cannot calibrate the sensor,
/// for example in a simulation or an observation run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Service {
    phase: Phase,
    pub(crate) reference_ppm: u16,
    pub(crate) duration_ms: u64,
    run: Option<u64>,
    remaining_ms: u64,
    error: Option<&'static str>,
    abc_hours: Option<u16>,
}

impl Service {
    #[cfg(test)]
    pub(crate) fn parse(state: &Value) -> Option<Self> {
        Calibration::decode(&state["co2_service"])
            .as_ref()
            .map(Self::from_report)
    }

    pub(crate) fn from_report(report: &Calibration) -> Self {
        let error = report.error.as_deref().map(|e| match e {
            "not_fresh_air" => "not_fresh_air",
            "no_reading" => "no_reading",
            "not_confirmed" => "not_confirmed",
            "rejected" => "rejected",
            "timeout" => "timeout",
            _ => "sensor_write",
        });
        Self {
            phase: report.phase,
            reference_ppm: report.reference_ppm,
            duration_ms: report.duration_ms,
            run: report.run,
            remaining_ms: report.remaining_ms,
            error,
            abc_hours: report.abc_hours,
        }
    }

    pub(crate) fn label(self, locale: crate::locale::Locale, key: Key) -> String {
        locale
            .text(key)
            .replace("{ppm}", &self.reference_ppm.to_string())
    }

    /// The ABC state the switch shows, None while unknown.
    pub(crate) fn abc(self, prefs: &Preferences) -> Option<bool> {
        if self.reference_ppm != 400 {
            return None;
        }
        let hours = self.abc_hours?;
        Some(prefs.co2_abc.unwrap_or(hours != 0))
    }
}

/// What the page shows for the owner's latest request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shown {
    Idle,
    /// Saved, not yet acknowledged by the station.
    Starting,
    Waiting(u64),
    Applying(u64),
    Done,
    Failed(Key),
}

pub(crate) fn shown(prefs: &Preferences, service: Service) -> Shown {
    if service.run != Some(prefs.co2_calibration_run) {
        return if prefs.co2_calibrate {
            Shown::Starting
        } else {
            Shown::Idle
        };
    }
    match service.phase {
        Phase::Waiting if prefs.co2_calibrate => Shown::Waiting(service.remaining_ms),
        Phase::Applying => Shown::Applying(service.remaining_ms),
        Phase::Finished => Shown::Done,
        Phase::Failed => Shown::Failed(match service.error {
            Some("not_fresh_air") => Key::Co2NotFreshAir,
            Some("no_reading") => Key::Co2NoReading,
            Some("not_confirmed") => Key::Co2NotConfirmed,
            Some("rejected") => Key::SensorResetRejected,
            Some("timeout") => Key::SensorResetTimedOut,
            _ => Key::SensorResetError,
        }),
        _ => Shown::Idle,
    }
}

impl App {
    /// None: not a calibration tap, the caller continues.
    pub(super) fn co2_input(&mut self, view: View, start: Point, end: Point) -> Option<bool> {
        let service = self.editors.offset.co2?;
        let save_error = self.screen.save_error;
        let prefs = &mut self.screen.prefs;
        match view {
            View::ResetCo2 => {
                if settings::switch_hit(0, start, end) {
                    let Some(current) = service.abc(prefs) else {
                        return Some(false);
                    };
                    prefs.co2_abc = Some(!current);
                    self.navigation
                        .motion
                        .switched(settings::row(0).center().y, !current);
                    return Some(true);
                }
                if !settings::footer_tapped(start, end) {
                    return Some(false);
                }
                match shown(prefs, service) {
                    Shown::Starting | Shown::Waiting(_) => prefs.withdraw_co2_calibration(),
                    Shown::Applying(_) => return Some(false),
                    _ if save_error => return Some(false),
                    _ => self.navigation.page = Page::Offset(View::Co2Confirm),
                }
                Some(true)
            }
            View::Co2Confirm => {
                match settings::dialog_choice(start, end) {
                    Some(true) => {
                        prefs.request_co2_calibration();
                    }
                    Some(false) => {}
                    None => return Some(false),
                }
                self.navigation.step_back(Page::Offset(View::ResetCo2));
                Some(true)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests;
