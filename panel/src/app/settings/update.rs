//! Actions of the update page.
use crate::{
    app::{installation::Phase as InstallPhase, App},
    input::geometry::{Area, Point},
    nav::Page,
    services::online::lcd::Phase,
    settings,
};
use std::time::Instant;

impl App {
    pub(crate) fn update_notice(&self) -> Option<Area> {
        let nav = &self.navigation;
        (nav.page.is_home()
            && self.maintenance.firmware.has_notice()
            && nav.motion.drag.is_none()
            && nav.motion.slide_ends().is_none())
        .then_some(Area::new(210., 0., 300., 72.))
    }

    pub(crate) fn needs_install_restart(&self) -> bool {
        self.maintenance.firmware.phase == Phase::Disabled
            && self.maintenance.installation.phase == InstallPhase::Done
    }

    pub(crate) fn update_input(&mut self, start: Point, end: Point) -> bool {
        let phase = self.maintenance.firmware.phase;
        if settings::footer_tapped(start, end) {
            if self.needs_install_restart() {
                self.go_to(Page::Installation);
                return true;
            }
            return if self.maintenance.firmware.can_download() {
                self.maintenance.firmware.download()
            } else if phase == Phase::Ready || self.maintenance.firmware.retry_install() {
                self.maintenance.firmware.install(Instant::now())
            } else {
                self.maintenance.firmware.check()
            };
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{input::geometry::point, touch::Pointer};

    #[test]
    fn unavailable_ota_ignores_the_button() {
        let mut n = App::co2();
        n.navigation.page = Page::Update;
        let at = point(360., 627.);
        n.input(Pointer::Down(at));
        assert!(!n.input(Pointer::Up(at)));
        assert_eq!(n.maintenance.firmware.phase, Phase::Disabled);
    }
}
