//! Weather and AQI charts, and the outdoor values of the home screen.
mod aqi;
#[cfg(test)]
mod home_tests;
pub(super) mod sky;
pub(in crate::ui) mod view;
pub(super) use view::Outside;

use super::{segments::Segments, *};
#[cfg(any(test, feature = "gpu-bench"))]
use crate::app::forecast::Source;
use crate::app::forecast::{
    data::{self, State},
    ForecastClock, View, MARGIN, WIDTH,
};

/// The button that fixes an empty forecast sits at the bottom, like other
/// page actions.
const FIX: Rect = settings::FOOTER;
