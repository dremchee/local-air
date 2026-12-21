//! The CO2 calibration page and its confirmation.
use crate::locale::Key;
use crate::offset::calibration::{shown, Shown};
use crate::ui::settings::{MUTED, SURFACE};
use crate::ui::widgets::{fit_label, Button};
use crate::ui::*;

impl Egui {
    /// The real CO2 page. False when the station offers no calibration.
    pub(super) fn co2_calibration_page(&self, app: &App, p: &Painter) -> bool {
        let Some(service) = app.editors.offset.co2 else {
            return false;
        };
        let prefs = &app.screen.prefs;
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
                app,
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
            .paint(p, crate::ui::settings::FOOTER),
            Shown::Applying(_) => air_ui::widget::footer::Action {
                text: &service.label(locale, Key::Co2Calibrate),
                kind: Button::Secondary,
                enabled: false,
            }
            .paint(p, crate::ui::settings::FOOTER),
            _ => air_ui::widget::footer::Action {
                text: &service.label(locale, Key::Co2Calibrate),
                kind: Button::Primary,
                enabled: !app.screen.save_error,
            }
            .paint(p, crate::ui::settings::FOOTER),
        }
        true
    }

    /// The confirmation with the fresh-air warning.
    pub(super) fn co2_confirm_page(&self, app: &App, p: &Painter) {
        let locale = app.screen.prefs.locale;
        self.dialog_message(
            p,
            Dialog::Air,
            locale.text(Key::Co2CalibrateAsk),
            &app.editors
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
            action_enabled: app.editors.offset.co2.is_some(),
        }
        .paint(p, crate::ui::settings::FOOTER);
    }
}
