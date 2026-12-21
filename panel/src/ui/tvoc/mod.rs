//! UI-only policy. An alert never resets the sensor or changes its timer.
use crate::{app::App, nav::Page, system::Power, Measurement};
use egui::{pos2, vec2, Pos2, Rect};
use std::cell::Cell;
mod startup;
#[cfg(test)]
mod tests;
mod view;
#[cfg(feature = "reset-sim")]
pub(super) use startup::paint_progress;
pub(super) use startup::Startup;

#[derive(Default)]
pub(crate) struct Tvoc {
    pub(super) initializing: bool,
    pub(super) battery: bool,
    warning: bool,
    pub(crate) pressed: bool,
    pub(super) help: Cell<Option<Rect>>,
    pub(crate) max_scroll: Cell<f32>,
}

pub(crate) fn ok() -> Rect {
    Rect::from_min_size(pos2(90., 567.), vec2(540., 80.))
}

impl Tvoc {
    pub(super) fn observe(&mut self, reading: &Measurement) {
        // The OEM runner presents both a restored baseline with a short
        // timer and a full initialization as Initializing to the display.
        self.initializing = reading.state == "initializing"
            || (reading.state == "preparing"
                && (reading.remaining_ms.is_some() || self.initializing));
        if !self.initializing {
            self.help.set(None);
        }
    }

    pub(crate) fn hit_help(&self, start: Pos2, end: Pos2) -> bool {
        self.initializing
            && self
                .help
                .get()
                .is_some_and(|r| r.contains(start) && r.contains(end))
    }

    pub(crate) fn sync_warning(&mut self, dismissed: bool) -> bool {
        // Attaching the charger must not acknowledge an already visible alert.
        let show = !dismissed && self.initializing && (self.battery || self.warning);
        if self.warning == show {
            return false;
        }
        self.warning = show;
        self.pressed = false;
        true
    }
}

impl App {
    pub(crate) fn tvoc_modal(&self) -> bool {
        self.sensors.tvoc.warning
            && self.navigation.page == Page::Sensors
            && self.power == Power::Closed
    }
}
