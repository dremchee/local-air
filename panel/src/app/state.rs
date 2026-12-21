//! Runtime application state. Navigation owns routes and gestures; the
//! feature groups own their editors and longer-lived service state.
use super::{
    mqtt::Mqtt,
    nav::{HistoryView, Navigation},
};
use crate::{history::Indices, screen::Screen, system::Power};
use std::time::Duration;

#[derive(Default)]
pub struct App {
    pub navigation: Navigation,
    pub history: HistoryView,
    pub screen: Screen,
    pub power: Power,
    pub can_shutdown: bool,
    pub connectivity: Connectivity,
    pub maintenance: Maintenance,
    pub editors: Editors,
    pub sensors: SensorState,
    /// Installed extensions, including the home carousel and quick tiles.
    pub packages: crate::app::packages::Registry,
    pub about: crate::about::About,
    pub(crate) forecast: crate::ui::forecast::Panel,
}

#[derive(Default)]
pub struct Connectivity {
    pub wifi: crate::wifi::Editor,
    pub wifi_reconnect: crate::wifi::reconnect::Reconnect,
    pub mqtt: Mqtt,
    pub web: crate::web::Access,
}

#[derive(Default)]
pub struct Maintenance {
    pub update: crate::update::Checker,
    pub installation: crate::app::installation::Installation,
    pub firmware: crate::services::online::Firmware,
    pub reset_pending: bool,
    pub reset_recovery_required: bool,
    pub(crate) reset_ready_at: Duration,
}

/// Drafts and input state shared by the settings screens.
#[derive(Default)]
pub struct Editors {
    pub datetime: crate::datetime::Editor,
    pub location: crate::location::Editor,
    pub weather: crate::settings::weather::Editor,
    pub offset: crate::offset::Editor,
    // Remember the last text layout during this session without writing to flash.
    pub(crate) english_input: bool,
    pub cjk: bool,
    pub(crate) package_keyboard: crate::wifi::Keyboard,
}

#[derive(Default)]
pub struct SensorState {
    pub can_pm25: bool,
    pub(super) pm25_masked: bool,
    pub(crate) indices: Option<Indices>,
    pub(crate) tvoc: crate::ui::tvoc::Tvoc,
    #[cfg(feature = "reset-sim")]
    pub(crate) reset_demo: Option<Box<crate::offset::demo::Session>>,
}
