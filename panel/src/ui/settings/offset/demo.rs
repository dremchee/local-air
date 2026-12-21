//! Optional in-memory pairing with the simulator. No command transport.
use super::View;
use crate::input::geometry::Point;
use crate::{
    app::App,
    locale::{Key, Locale},
    settings,
    ui::{tvoc, typography, widgets},
    Egui, Result,
};
use air_service::simulation::{
    reset::{Decision, Interactive, Phase, Progress, Report, Sensor},
    Snapshot,
};
use egui::{pos2, Align2, Color32, Painter, Rect};

#[derive(Default)]
pub(crate) struct Session {
    sim: Interactive,
    displayed: Option<Report>,
}

impl Egui {
    /// Render inputs are the same JSON fields as for a recorded snapshot.
    /// Call after a touch and before painting. Only virtual time advances.
    pub fn reset_demo_at(&mut self, app: &mut App, now_ms: u64) -> Result<Snapshot> {
        let mut session = app.sensors.reset_demo.take().unwrap_or_default();
        let state = session.sim.advance_to(now_ms);
        app.observe(&serde_json::to_value(state)?)?;
        session.displayed = state.reset;
        app.sensors.reset_demo = Some(session);
        Ok(state)
    }
}

fn name(view: View) -> &'static str {
    if view == View::ResetCo2 {
        "CO2"
    } else {
        "tVOC"
    }
}

impl Session {
    fn channel(&self, view: View) -> Option<(Sensor, Progress)> {
        let report = self.displayed?;
        match view {
            View::ResetCo2 => Some((Sensor::Co2, report.co2)),
            View::ResetTvoc => Some((Sensor::Tvoc, report.tvoc)),
            _ => None,
        }
    }

    pub(super) fn blocks_back(&self, view: View) -> bool {
        matches!(view, View::ResetCo2 | View::ResetTvoc)
            && self
                .channel(view)
                .is_none_or(|(_, progress)| progress.phase == Phase::Confirm)
    }

    pub(super) fn input(&mut self, view: View, start: Point, end: Point) -> Option<bool> {
        if !matches!(view, View::ResetCo2 | View::ResetTvoc) {
            return None;
        }
        let Some((sensor, progress)) = self.channel(view) else {
            return Some(false);
        };
        let hit = |r: Rect| start.inside(r) && end.inside(r);
        let choice = match progress.phase {
            Phase::Confirm => match settings::dialog_choice(start, end) {
                Some(false) => Decision::Cancel,
                Some(true) => Decision::Confirm,
                None => return Some(false),
            },
            Phase::Initializing => return None,
            _ if settings::footer_tapped(start, end) => Decision::Open,
            _ => return None,
        };
        let accepted = self.sim.decide(sensor, choice);
        if accepted {
            // Do not accept another action until the new controls are shown.
            self.displayed = None;
        }
        Some(accepted)
    }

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
            widgets::interval(locale, 5)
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
            crate::settings::MUTED,
            600.,
        );
        air_ui::widget::footer::Action {
            text: locale.text(Key::Reset),
            kind: widgets::Button::Secondary,
            enabled: true,
        }
        .paint(p, crate::settings::FOOTER);
    }
}
