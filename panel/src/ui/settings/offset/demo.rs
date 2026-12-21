//! Pages of the simulated sensor reset.
use crate::{
    app::App,
    locale::{Key, Locale},
    offset::{demo::Session, View},
    ui::{settings, tvoc, typography, widgets},
    Egui,
};
use air_service::simulation::reset::{Phase, Sensor};
use egui::{pos2, Align2, Color32, Painter};

fn name(view: View) -> &'static str {
    if view == View::ResetCo2 {
        "CO2"
    } else {
        "tVOC"
    }
}

impl Session {
    pub(super) fn confirmation(&self, app: &App, view: View, p: &Painter, ui: &Egui) -> bool {
        if !self
            .channel(view)
            .is_some_and(|(_, s)| s.phase == Phase::Confirm)
        {
            return false;
        }
        let locale = app.screen.prefs.locale;
        ui.dialog_message(
            p,
            crate::ui::Dialog::Sensor,
            &locale
                .text(Key::SensorResetAsk)
                .replace("{sensor}", name(view)),
            locale.text(Key::SensorResetSimulation),
        );
        air_ui::widget::footer::Actions {
            cancel: locale.text(Key::Cancel),
            action: locale.text(Key::Reset),
            kind: widgets::Button::Destructive,
            cancel_enabled: true,
            action_enabled: true,
        }
        .paint(p, settings::FOOTER);
        true
    }

    pub(super) fn page(&self, view: View, p: &Painter, locale: Locale) {
        let Some((sensor, progress)) = self.channel(view) else {
            return;
        };
        let co2 = sensor == Sensor::Co2;
        if progress.phase == Phase::Initializing {
            let note = locale
                .text(Key::SensorResetBusy)
                .replace("{sensor}", name(view));
            let total = sensor.duration_ms() as f32;
            tvoc::paint_progress(
                p,
                locale,
                &note,
                progress.remaining_ms.div_ceil(1000),
                1. - progress.remaining_ms as f32 / total,
            );
            return;
        }
        let duration = if co2 {
            crate::screen::pages::interval(locale, 5)
        } else {
            locale.text(Key::FourHours).into()
        };
        let mut info = locale
            .text(Key::SensorResetDuration)
            .replace("{duration}", &duration);
        let status = match progress.phase {
            Phase::Cancelled => Some(Key::SensorResetCancelled),
            Phase::Finished => Some(Key::SensorResetFinished),
            _ => None,
        };
        if let Some(key) = status {
            info.push_str("\n\n");
            info.push_str(locale.text(key));
        }
        typography::BODY
            .layout(p, &info, 660., Color32::WHITE)
            .paint(p, pos2(30., 120.));
        widgets::fit_label(
            p,
            360.,
            560.,
            Align2::CENTER_CENTER,
            locale.text(Key::SensorResetSimulation),
            crate::ui::settings::MUTED,
            600.,
        );
        air_ui::widget::footer::Action {
            text: locale.text(Key::Reset),
            kind: widgets::Button::Secondary,
            enabled: true,
        }
        .paint(p, crate::ui::settings::FOOTER);
    }
}
