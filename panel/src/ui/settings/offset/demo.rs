//! Optional in-memory pairing with the simulator. No command transport.
use super::View;
use crate::{
    locale::{Key, Locale},
    reset,
    ui::{tvoc, widgets},
    Egui, Result,
};
use egui::{pos2, vec2, Align2, Color32, FontId, Painter, Pos2, Rect};
use local_air::simulation::{
    reset::{Decision, Interactive, Phase, Progress, Report, Sensor},
    Snapshot,
};

#[derive(Default)]
pub(crate) struct Session {
    sim: Interactive,
    displayed: Option<Report>,
}

impl Egui {
    /// Render inputs are the same JSON fields as for a recorded snapshot.
    /// Call after a touch and before painting. Only virtual time advances.
    pub fn reset_demo_at(&mut self, now_ms: u64) -> Result<Snapshot> {
        let mut session = self.nav.reset_demo.take().unwrap_or_default();
        let state = session.sim.advance_to(now_ms);
        self.update(&serde_json::to_value(state)?)?;
        session.displayed = state.reset;
        self.nav.reset_demo = Some(session);
        Ok(state)
    }
}

fn button() -> Rect {
    Rect::from_min_size(pos2(60., 620.), vec2(600., 80.))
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

    pub(super) fn input(&mut self, view: View, start: Pos2, end: Pos2) -> Option<bool> {
        if !matches!(view, View::ResetCo2 | View::ResetTvoc) {
            return None;
        }
        let Some((sensor, progress)) = self.channel(view) else {
            return Some(false);
        };
        let hit = |r: Rect| r.contains(start) && r.contains(end);
        let choice = match progress.phase {
            Phase::Confirm => {
                let (cancel, confirm) = reset::View::Main.buttons();
                if hit(cancel) {
                    Decision::Cancel
                } else if hit(confirm) {
                    Decision::Confirm
                } else {
                    return Some(false);
                }
            }
            Phase::Initializing => return None,
            _ if hit(button()) => Decision::Open,
            _ => return None,
        };
        let accepted = self.sim.decide(sensor, choice);
        if accepted {
            // Do not accept another action until the new controls are shown.
            self.displayed = None;
        }
        Some(accepted)
    }

    pub(super) fn confirmation(&self, view: View, p: &Painter, locale: Locale) -> bool {
        if !self
            .channel(view)
            .is_some_and(|(_, s)| s.phase == Phase::Confirm)
        {
            return false;
        }
        // QConfirmPage inherits the white QMsgPage panel and its footer.
        let panel = Rect::from_min_size(pos2(60., 110.), vec2(600., 360.));
        p.rect_filled(panel, 24., Color32::WHITE);
        let mut job = egui::text::LayoutJob::simple(
            locale
                .text(Key::SensorResetAsk)
                .replace("{sensor}", name(view)),
            FontId::proportional(30.),
            Color32::from_gray(102),
            440.,
        );
        job.halign = egui::Align::Center;
        let text = p.layout_job(job);
        let y = panel.center().y - text.size().y / 2.;
        p.galley(pos2(360., y.round()), text, Color32::BLACK);
        let (cancel, confirm) = reset::View::Main.buttons();
        widgets::Button::Secondary.paint(p, cancel, locale.text(Key::Cancel), true);
        widgets::Button::Secondary.paint(p, confirm, locale.text(Key::Reset), true);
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
        let body = p.layout(info, FontId::proportional(30.), Color32::WHITE, 660.);
        p.galley(pos2(30., 120.), body, Color32::WHITE);
        widgets::fit_label(
            p,
            360.,
            560.,
            Align2::CENTER_CENTER,
            locale.text(Key::SensorResetSimulation),
            crate::settings::MUTED,
            600.,
        );
        widgets::Button::Secondary.paint(p, button(), locale.text(Key::Reset), true);
    }
}
