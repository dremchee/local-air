//! Runtime application state. The navigation and chart interaction state
//! live in nav; hardware and feature state are owned by the application.
use super::nav::{HistoryView, Navigation};
use crate::{history::Indices, screen::Screen, system::Power};
use std::time::Duration;

#[derive(Default)]
pub struct App {
    pub navigation: Navigation,
    pub history: HistoryView,
    pub screen: Screen,
    pub datetime: crate::datetime::Editor,
    pub power: Power,
    // Remember the last text layout during this session without writing to flash.
    pub(crate) english_input: bool,
    pub wifi: crate::wifi::Editor,
    pub cjk: bool,
    /// Installed extension packages. The menu shows the Add-ons tile only
    /// while there is one.
    pub packages: crate::app::packages::Registry,
    /// The keyboard of the package text page.
    pub(crate) package_keyboard: crate::wifi::Keyboard,
    pub about: crate::about::About,
    pub update: crate::update::Checker,
    pub installation: crate::app::installation::Installation,
    pub firmware: crate::services::online::Firmware,
    pub location: crate::location::Editor,
    pub weather: crate::settings::weather::Editor,
    pub(crate) forecast: crate::ui::forecast::Panel,
    pub web: crate::web::Access,
    pub mqtt: crate::mqtt_panel::Status,
    pub mqtt_refresh: bool,
    pub wifi_reconnect: crate::wifi::reconnect::Reconnect,
    pub mqtt_report: crate::app::mqtt::report::Report,
    pub mqtt_cli: bool,
    pub broker: crate::mqtt_settings::Editor,
    pub mqtt_revision: Option<u64>,
    pub(crate) mqtt_pending_revision: Option<u64>,
    pub(crate) mqtt_unsynced_revision: Option<u64>,
    pub reset_pending: bool,
    pub reset_recovery_required: bool,
    pub(crate) reset_ready_at: Duration,
    #[cfg(feature = "reset-sim")]
    pub(crate) reset_demo: Option<Box<crate::offset::demo::Session>>,
    pub can_shutdown: bool,
    pub can_pm25: bool,
    pub(super) pm25_masked: bool,
    pub offset: crate::offset::Editor,
    pub(crate) indices: Option<Indices>,
    pub(crate) tvoc: crate::ui::tvoc::Tvoc,
}
