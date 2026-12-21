//! Optional in-memory pairing with the simulator. No command transport.
use super::View;
use crate::{app::App, input::geometry::Point, settings, Result};
use air_service::simulation::{
    reset::{Decision, Interactive, Phase, Progress, Report, Sensor},
    Snapshot,
};

#[derive(Default)]
pub(crate) struct Session {
    sim: Interactive,
    displayed: Option<Report>,
}

impl App {
    /// Render inputs are the same JSON fields as for a recorded snapshot.
    /// Call after a touch and before painting. Only virtual time advances.
    pub fn reset_demo_at(&mut self, now_ms: u64) -> Result<Snapshot> {
        let mut session = self.sensors.reset_demo.take().unwrap_or_default();
        let state = session.sim.advance_to(now_ms);
        self.observe(&serde_json::to_value(state)?)?;
        session.displayed = state.reset;
        self.sensors.reset_demo = Some(session);
        Ok(state)
    }
}

impl Session {
    pub(crate) fn channel(&self, view: View) -> Option<(Sensor, Progress)> {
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
}
