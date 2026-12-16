//! First start of a standalone panel. Keep language and Wi-Fi settings reusable.
use crate::nav::{Navigation, Page};

impl Navigation {
    pub fn begin_guide(&mut self) {
        self.screen.prefs.setup_pending = true;
        self.page = Page::Language;
    }

    pub fn resume_guide(&mut self) {
        if self.screen.prefs.setup_pending {
            self.begin_guide();
        }
    }

    pub(crate) fn finish_guide(&mut self) {
        self.close_wifi();
        self.screen.prefs.setup_pending = false;
        self.page = Page::Sensors;
    }
}

#[cfg(test)]
mod tests;
