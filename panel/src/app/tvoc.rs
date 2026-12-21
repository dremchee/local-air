//! TVOC warm-up state. An alert never resets the sensor or changes its timer.
use super::{measurements::Measurement, nav::Page, App};
use crate::{
    input::geometry::{Area, Point},
    system::Power,
};
use std::cell::Cell;

#[derive(Default)]
pub(crate) struct Tvoc {
    pub(crate) initializing: bool,
    pub(crate) battery: bool,
    warning: bool,
    pub(crate) pressed: bool,
    pub(crate) help: Cell<Option<Area>>,
    pub(crate) max_scroll: Cell<f32>,
}

/// The button that acknowledges the battery warning.
pub(crate) const OK: Area = Area::new(90., 567., 540., 80.);

impl Tvoc {
    pub(crate) fn observe(&mut self, reading: &Measurement) {
        // The OEM runner presents both a restored baseline with a short
        // timer and a full initialization as Initializing to the display.
        self.initializing = reading.state == "initializing"
            || (reading.state == "preparing"
                && (reading.remaining_ms.is_some() || self.initializing));
        if !self.initializing {
            self.help.set(None);
        }
    }

    pub(crate) fn hit_help(&self, start: Point, end: Point) -> bool {
        self.initializing
            && self
                .help
                .get()
                .is_some_and(|r| start.inside(r) && end.inside(r))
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
