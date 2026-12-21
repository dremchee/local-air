//! The web access page.
use crate::{app::App, locale::Key, settings};
use air_ui::widget::list::{Item, Line, List};

impl App {
    /// The web access page: one switch that starts the web interface. The
    /// address, the QR code and approvals are drawn below it.
    pub(crate) fn web_list(&self) -> List<'static, ()> {
        let line = Line::Switch {
            name: self.screen.prefs.locale.text(Key::WebStart),
            on: self.screen.prefs.web_enabled,
            available: true,
        };
        List::new(settings::LIST_ROWS, vec![Item::new(line, ())])
    }
}
