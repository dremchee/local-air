//! Runtime application state. Navigation owns routes and gestures; the
//! feature groups own their editors and longer-lived service state.
use super::{
    mqtt::Mqtt,
    nav::{HistoryView, Navigation},
    station::Station,
};
use crate::{
    history::Indices,
    screen::{Mode, Screen},
    system::{Power, Supply},
    wifi_driver::Link,
};
use std::time::Duration;

#[derive(Default)]
pub struct App {
    pub navigation: Navigation,
    pub history: HistoryView,
    pub screen: Screen,
    pub power: Power,
    pub can_shutdown: bool,
    /// Charge percent, None until the gauge has been read.
    pub battery: Option<u8>,
    pub supply: Option<Supply>,
    pub connectivity: Connectivity,
    pub maintenance: Maintenance,
    pub editors: Editors,
    pub sensors: SensorState,
    pub station: Station,
    /// Installed extensions, including the home carousel and quick tiles.
    pub packages: crate::app::packages::Registry,
    pub about: crate::about::About,
    pub(crate) forecast: super::forecast::Panel,
    /// Counts changes to what the home cards show. The renderer compares it
    /// with the count of its cached surfaces.
    pub(crate) home_revision: u64,
    /// The height of wrapped text in the fonts of the display.
    pub(crate) text: air_ui::text::Measure,
}

impl App {
    pub(crate) fn touch_home(&mut self) {
        self.home_revision = self.home_revision.wrapping_add(1);
    }

    /// The icon, TVOC warning and idle timers all use the last confirmed supply.
    pub fn update_supply(&mut self, status: &str) -> bool {
        let Some(supply) = Supply::parse(status) else {
            return false;
        };
        let changed = self.supply.replace(supply) != Some(supply);
        self.sensors.tvoc.battery = supply == Supply::Battery;
        self.sync_tvoc_warning() || (changed && self.screen.mode == Mode::Active)
    }

    /// The header is live, but the quick menu shares the cached swipe surface.
    pub fn set_link(&mut self, link: Link, elapsed: Duration) -> bool {
        let icon = link_icon(link, elapsed);
        let shown = &mut self.connectivity.link;
        if shown.link == link && shown.icon == icon {
            return false;
        }
        let address_changed = (shown.link == Link::NoAddress) != (link == Link::NoAddress);
        *shown = LinkStatus { link, icon };
        if address_changed {
            self.touch_home();
        }
        true
    }
}

/// The Wi-Fi link of the header and its current icon frame.
pub(crate) struct LinkStatus {
    pub link: Link,
    pub icon: &'static str,
}

impl Default for LinkStatus {
    fn default() -> Self {
        Self {
            link: Link::Online(Some(4)),
            icon: "wifi_signal4",
        }
    }
}

#[derive(Default)]
pub struct Connectivity {
    pub(crate) link: LinkStatus,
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
    pub(crate) tvoc: super::tvoc::Tvoc,
    #[cfg(feature = "reset-sim")]
    pub(crate) reset_demo: Option<Box<crate::offset::demo::Session>>,
}

/// The bars run while a connection is in progress.
fn link_icon(link: Link, elapsed: Duration) -> &'static str {
    let level = match link {
        Link::Offline => return "wifi_disconnected",
        Link::NoAddress => return "wifi_unusable",
        Link::Joining => ((elapsed.as_millis() / 500 + 1) % 4 + 1) as u8,
        Link::Online(level) => level.unwrap_or(4),
    };
    match level {
        1 => "wifi_signal1",
        2 => "wifi_signal2",
        3 => "wifi_signal3",
        _ => "wifi_signal4",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joining_cycles_without_changing_the_link() {
        for (ms, icon) in [
            (0, "wifi_signal2"),
            (499, "wifi_signal2"),
            (500, "wifi_signal3"),
            (1000, "wifi_signal4"),
            (1500, "wifi_signal1"),
            (2000, "wifi_signal2"),
        ] {
            assert_eq!(link_icon(Link::Joining, Duration::from_millis(ms)), icon);
        }
    }
}
