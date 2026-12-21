//! First start of a standalone panel. Reuse the regular settings editors.
use crate::{app::App, location, nav::Page};

impl App {
    pub fn begin_guide(&mut self) {
        self.screen.prefs.setup_pending = true;
        self.navigation.page = Page::Language;
    }

    /// The first setup is not finished yet.
    pub fn guide_pending(&self) -> bool {
        self.screen.prefs.setup_pending
    }

    pub fn resume_guide(&mut self) {
        if self.screen.prefs.setup_pending {
            self.begin_guide();
        }
    }

    pub(crate) fn guide_location(&mut self) {
        // Leave the Wi-Fi page before draining its scan so close_wifi does
        // not navigate back to the language selection.
        self.navigation.page = Page::Location(location::View::Main);
        self.close_wifi();
    }

    pub(crate) fn finish_guide(&mut self) {
        self.screen.prefs.setup_pending = false;
        self.navigation.page = Page::Sensors;
    }
}

#[cfg(test)]
mod tests;
