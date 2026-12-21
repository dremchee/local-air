//! Pages with two mutually exclusive choices on one settings tile. The
//! offset editor shows two of them, each with its own moving selection.
use super::settings;
use crate::input::geometry::{Area, Point};
use air_ui::widget::Segmented;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Segments {
    Power,
    History,
    Sign,
    Amount,
    Occurrence,
    Forecast,
}

impl Segments {
    pub fn bounds(self) -> Area {
        match self {
            Self::Power | Self::Sign | Self::Occurrence => settings::row(0),
            Self::Amount => settings::row(1),
            Self::History | Self::Forecast => settings::row(5),
        }
    }

    pub fn pick(self, start: Point, end: Point) -> Option<bool> {
        Segmented::pick(self.bounds().into(), start, end)
    }
}
