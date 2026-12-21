//! Fresh-air calibration for both sensors and the S8 ABC switch. The panel only saves
//! the owner's request in the display profile. The station performs the
//! writes and reports `co2_service` in its state.
use super::View;
use crate::locale::Key;
use crate::screen::Preferences;
use crate::settings::{self, MUTED, SURFACE};
use crate::ui::widgets::{fit_label, Button};
use crate::ui::*;
use crate::{app::App, nav::Page};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Phase {
    #[default]
    Idle,
    Waiting,
    Applying,
    Finished,
    Failed,
}

/// The station's report. None when the station cannot calibrate the sensor,
/// for example in a simulation or an observation run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Service {
    phase: Phase,
    reference_ppm: u16,
    duration_ms: u64,
    run: Option<u64>,
    remaining_ms: u64,
    error: Option<&'static str>,
    abc_hours: Option<u16>,
}

impl Service {
    pub(crate) fn parse(state: &Value) -> Option<Self> {
        let s = state.get("co2_service")?;
        let phase = match s["phase"].as_str()? {
            "idle" => Phase::Idle,
            "waiting" => Phase::Waiting,
            "applying" => Phase::Applying,
            "finished" => Phase::Finished,
            "failed" => Phase::Failed,
            _ => return None,
        };
        let error = s["error"].as_str().map(|e| match e {
            "not_fresh_air" => "not_fresh_air",
            "no_reading" => "no_reading",
            "not_confirmed" => "not_confirmed",
            "rejected" => "rejected",
            "timeout" => "timeout",
            _ => "sensor_write",
        });
        // Reports from older S8 collectors omit the reference and duration.
        let reference_ppm = match s.get("reference_ppm").map(Value::as_u64) {
            None | Some(Some(400)) => 400,
            Some(Some(405)) => 405,
            _ => return None,
        };
        let duration_ms =
            s["duration_ms"]
                .as_u64()
                .filter(|&v| v > 0)
                .unwrap_or(if reference_ppm == 405 {
                    300_000
                } else {
                    246_000
                });
        Some(Self {
            phase,
            reference_ppm,
            duration_ms,
            run: s["run"].as_u64(),
            remaining_ms: s["remaining_ms"].as_u64().unwrap_or(0),
            error,
            abc_hours: s["abc_hours"].as_u64().and_then(|h| u16::try_from(h).ok()),
        })
    }

    fn label(self, locale: crate::locale::Locale, key: Key) -> String {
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

impl Egui {
    /// The real CO2 page. False when the station offers no calibration.
    pub(super) fn co2_calibration_page(&self, p: &Painter) -> bool {
        let Some(service) = self.app.editors.offset.co2 else {
            return false;
        };
        let prefs = &self.app.screen.prefs;
        let locale = prefs.locale;
        let white = Color32::WHITE;
        let hint = if service.reference_ppm == 405 {
            fit_label(
                p,
                60.,
                160.,
                Align2::LEFT_CENTER,
                "Sensirion SCD30",
                white,
                600.,
            );
            Key::Co2Scd30Hint
        } else {
            let abc = service.abc(prefs);
            self.switch_row(
                p,
                0,
                locale.text(Key::Co2Abc),
                abc.unwrap_or(false),
                abc.is_some(),
            );
            Key::Co2AbcHint
        };
        typography::NOTE
            .layout(p, locale.text(hint), 600., MUTED)
            .paint(p, pos2(60., 215.));

        p.rect_filled(
            Rect::from_min_size(pos2(30., 380.), vec2(660., 210.)),
            16.,
            SURFACE,
        );
        let state = shown(prefs, service);
        let (heading, detail, ink) = match state {
            Shown::Waiting(ms) | Shown::Applying(ms) => {
                let track = Rect::from_min_size(pos2(60., 555.), vec2(600., 7.));
                p.rect_filled(track, 3.5, color::PROGRESS_TRACK);
                let done = 1. - ms.min(service.duration_ms) as f32 / service.duration_ms as f32;
                let filled = track.width() * done;
                if filled >= 1. {
                    let bar = Rect::from_min_size(track.min, vec2(filled, track.height()));
                    p.rect_filled(bar, 3.5, ACCENT);
                }
                let heading = if matches!(state, Shown::Waiting(_)) {
                    Key::Co2CalibrationIn
                } else {
                    Key::Co2CalibrationApplying
                };
                (heading, crate::app::measurements::countdown(ms), white)
            }
            Shown::Starting => (
                Key::Co2Calibration,
                locale.text(Key::Pm25Starting).into(),
                white,
            ),
            Shown::Done => (
                Key::Co2Calibration,
                service.label(locale, Key::Co2CalibrationDone),
                white,
            ),
            Shown::Failed(e) => (
                Key::Co2Calibration,
                locale.text(e).into(),
                color::ERROR_TEXT,
            ),
            Shown::Idle => (
                Key::Co2Calibration,
                service.label(locale, Key::Co2CalibrationAbout),
                white,
            ),
        };
        fit_label(
            p,
            60.,
            415.,
            Align2::LEFT_CENTER,
            locale.text(heading),
            MUTED,
            600.,
        );
        let at = pos2(60., 445.);
        if matches!(state, Shown::Waiting(_) | Shown::Applying(_)) {
            p.text(at, Align2::LEFT_TOP, detail, FontId::proportional(52.), ink);
        } else {
            typography::BODY.layout(p, &detail, 600., ink).paint(p, at);
        }
        match state {
            Shown::Starting | Shown::Waiting(_) => air_ui::widget::footer::Action {
                text: locale.text(Key::Cancel),
                kind: Button::Secondary,
                enabled: true,
            }
            .paint(p, crate::settings::FOOTER),
            Shown::Applying(_) => air_ui::widget::footer::Action {
                text: &service.label(locale, Key::Co2Calibrate),
                kind: Button::Secondary,
                enabled: false,
            }
            .paint(p, crate::settings::FOOTER),
            _ => air_ui::widget::footer::Action {
                text: &service.label(locale, Key::Co2Calibrate),
                kind: Button::Primary,
                enabled: !self.app.screen.save_error,
            }
            .paint(p, crate::settings::FOOTER),
        }
        true
    }

    /// The confirmation with the fresh-air warning.
    pub(super) fn co2_confirm_page(&self, p: &Painter) {
        let locale = self.app.screen.prefs.locale;
        self.dialog_message(
            p,
            Dialog::Air,
            locale.text(Key::Co2CalibrateAsk),
            &self
                .app
                .editors
                .offset
                .co2
                .map(|s| s.label(locale, Key::Co2CalibrateWarning))
                .unwrap_or_else(|| locale.text(Key::SensorResetUnsupported).to_owned()),
        );
        air_ui::widget::footer::Actions {
            cancel: locale.text(Key::Cancel),
            action: locale.text(Key::Co2CalibrateStart),
            kind: Button::Primary,
            cancel_enabled: true,
            action_enabled: self.app.editors.offset.co2.is_some(),
        }
        .paint(p, crate::settings::FOOTER);
    }
}

impl App {
    /// None: not a calibration tap, the caller continues.
    pub(super) fn co2_input(&mut self, view: View, start: Pos2, end: Pos2) -> Option<bool> {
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
                    return Some(true);
                }
                if !crate::settings::footer_tapped(start, end) {
                    return Some(false);
                }
                match shown(prefs, service) {
                    Shown::Starting | Shown::Waiting(_) => prefs.co2_calibrate = false,
                    Shown::Applying(_) => return Some(false),
                    _ if save_error => return Some(false),
                    _ => self.navigation.page = Page::Offset(View::Co2Confirm),
                }
                Some(true)
            }
            View::Co2Confirm => {
                match crate::settings::dialog_choice(start, end) {
                    Some(true) => {
                        prefs.co2_calibrate = true;
                        prefs.co2_calibration_run = prefs.co2_calibration_run.wrapping_add(1);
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
