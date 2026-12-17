//! Fresh-air calibration of the S8 and its ABC switch. The panel only saves
//! the owner's request in the display profile. The station performs the
//! writes and reports `co2_service` in its state.
use super::View;
use crate::locale::Key;
use crate::nav::{Navigation, Page};
use crate::screen::Preferences;
use crate::settings::{self, MUTED, TILE};
use crate::ui::widgets::{fit_label, Button};
use crate::ui::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Phase {
    #[default]
    Idle,
    Waiting,
    Applying,
    Finished,
    Failed,
}

/// The station's report. None when the station cannot write to the S8,
/// for example in a simulation or an observation run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Service {
    phase: Phase,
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
        Some(Self {
            phase,
            run: s["run"].as_u64(),
            remaining_ms: s["remaining_ms"].as_u64().unwrap_or(0),
            error,
            abc_hours: s["abc_hours"].as_u64().and_then(|h| u16::try_from(h).ok()),
        })
    }

    /// The ABC state the switch shows, None while unknown.
    pub(crate) fn abc(self, prefs: &Preferences) -> Option<bool> {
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

fn button() -> Rect {
    Rect::from_min_size(pos2(60., 620.), vec2(600., 80.))
}

/// Total of the station's settle and apply times, for the progress bar.
const DURATION_MS: u64 = 246_000;

impl Egui {
    /// The real CO2 page. False when the station offers no calibration.
    pub(super) fn co2_calibration_page(&self, p: &Painter) -> bool {
        let Some(service) = self.nav.offset.co2 else {
            return false;
        };
        let prefs = &self.nav.screen.prefs;
        let locale = prefs.locale;
        let white = Color32::WHITE;
        let abc = service.abc(prefs);
        self.switch_row(
            p,
            0,
            locale.text(Key::Co2Abc),
            abc.unwrap_or(false),
            abc.is_some(),
        );
        let hint = p.layout(
            locale.text(Key::Co2AbcHint).to_owned(),
            FontId::proportional(24.),
            MUTED,
            600.,
        );
        p.galley(pos2(60., 215.), hint, MUTED);

        p.rect_filled(
            Rect::from_min_size(pos2(30., 380.), vec2(660., 210.)),
            16.,
            TILE,
        );
        let state = shown(prefs, service);
        let (heading, detail, ink) = match state {
            Shown::Waiting(ms) | Shown::Applying(ms) => {
                let track = Rect::from_min_size(pos2(60., 555.), vec2(600., 7.));
                p.rect_filled(track, 3.5, Color32::from_white_alpha(48));
                let done = 1. - ms.min(DURATION_MS) as f32 / DURATION_MS as f32;
                let filled = track.width() * done;
                if filled >= 1. {
                    let bar = Rect::from_min_size(track.min, vec2(filled, track.height()));
                    p.rect_filled(bar, 3.5, Color32::from_rgb(135, 155, 255));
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
                locale.text(Key::Co2CalibrationDone).into(),
                white,
            ),
            Shown::Failed(e) => (
                Key::Co2Calibration,
                locale.text(e).into(),
                Color32::from_rgb(255, 164, 151),
            ),
            Shown::Idle => (
                Key::Co2Calibration,
                locale.text(Key::Co2CalibrationAbout).into(),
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
        let size = if matches!(state, Shown::Waiting(_) | Shown::Applying(_)) {
            52.
        } else {
            28.
        };
        let body = p.layout(detail, FontId::proportional(size), ink, 600.);
        p.galley(pos2(60., 445.), body, ink);
        match state {
            Shown::Starting | Shown::Waiting(_) => {
                Button::Secondary.paint(p, button(), locale.text(Key::Cancel), true)
            }
            Shown::Applying(_) => {
                Button::Secondary.paint(p, button(), locale.text(Key::Co2Calibrate), false)
            }
            _ => Button::Primary.paint(
                p,
                button(),
                locale.text(Key::Co2Calibrate),
                !self.nav.screen.save_error,
            ),
        }
        true
    }

    /// The confirmation with the fresh-air warning.
    pub(super) fn co2_confirm_page(&self, p: &Painter) {
        let locale = self.nav.screen.prefs.locale;
        self.image(p, "back", 30., 30.);
        let panel = Rect::from_min_size(pos2(60., 110.), vec2(600., 400.));
        p.rect_filled(panel, 24., Color32::WHITE);
        let ink = Color32::from_gray(102);
        let mut job = egui::text::LayoutJob::simple(
            locale.text(Key::Co2CalibrateWarning).to_owned(),
            FontId::proportional(25.),
            ink,
            520.,
        );
        job.halign = egui::Align::Center;
        let message = p.layout_job(job);
        let top = (panel.center().y - (message.size().y + 56.) / 2.).round();
        fit_label(
            p,
            360.,
            top + 18.,
            Align2::CENTER_CENTER,
            locale.text(Key::Co2CalibrateAsk),
            Color32::BLACK,
            520.,
        );
        p.galley(pos2(360., top + 56.), message, ink);
        let (cancel, confirm) = crate::reset::View::Main.buttons();
        Button::Secondary.paint(p, cancel, locale.text(Key::Cancel), true);
        Button::Primary.paint(p, confirm, locale.text(Key::Co2CalibrateStart), true);
    }
}

impl Navigation {
    /// None: not a calibration tap, the caller continues.
    pub(super) fn co2_input(&mut self, view: View, start: Pos2, end: Pos2) -> Option<bool> {
        let service = self.offset.co2?;
        let hit = |r: Rect| r.contains(start) && r.contains(end);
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
                if !hit(button()) {
                    return Some(false);
                }
                match shown(prefs, service) {
                    Shown::Starting | Shown::Waiting(_) => prefs.co2_calibrate = false,
                    Shown::Applying(_) => return Some(false),
                    _ if save_error => return Some(false),
                    _ => self.page = Page::Offset(View::Co2Confirm),
                }
                Some(true)
            }
            View::Co2Confirm => {
                let (cancel, confirm) = crate::reset::View::Main.buttons();
                if hit(confirm) {
                    prefs.co2_calibrate = true;
                    prefs.co2_calibration_run = prefs.co2_calibration_run.wrapping_add(1);
                } else if !hit(cancel) {
                    return Some(false);
                }
                self.page = Page::Offset(View::ResetCo2);
                Some(true)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests;
