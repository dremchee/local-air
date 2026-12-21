//! Actions of the update page.
use crate::{
    app::{installation::Phase as InstallPhase, App},
    input::geometry::Point,
    nav::Page,
    services::online::lcd::Phase,
    settings,
};
use std::time::Instant;

impl App {
    pub(crate) fn needs_install_restart(&self) -> bool {
        self.maintenance.firmware.phase == Phase::Disabled
            && self.maintenance.installation.phase == InstallPhase::Done
    }

    pub(crate) fn update_input(&mut self, start: Point, end: Point) -> bool {
        let row = |i| settings::hit(i, start, end);
        let phase = self.maintenance.firmware.phase;
        if phase == Phase::Confirm {
            if settings::footer_tapped(start, end) {
                return self.maintenance.firmware.cancel();
            }
            return row(4) && self.maintenance.firmware.approve(Instant::now());
        }
        if settings::footer_tapped(start, end) {
            if self.needs_install_restart() {
                self.go_to(Page::Installation);
                return true;
            }
            return if self.maintenance.firmware.can_download() {
                self.maintenance.firmware.download()
            } else if phase == Phase::Ready || self.maintenance.firmware.retry_install() {
                self.maintenance.firmware.review(Instant::now())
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
