use crate::locale::Key;
use crate::ui::*;
use crate::units::View;

impl Egui {
    pub(in crate::ui) fn units_page(&self, app: &App, p: &Painter) -> bool {
        let Page::Units(view) = app.navigation.page else {
            return false;
        };
        let units = app.screen.prefs.units;
        let locale = app.screen.prefs.locale;
        let title = match view {
            View::Main => Key::Units,
            View::Standard | View::HistoryStandard => Key::AirStandard,
            View::Temperature => Key::Temperature,
            View::Tvoc => Key::Tvoc,
        };
        self.page_header(app, p, locale.text(title));
        crate::units::list(view, &units, locale, &app.text)
            .paint(p, self.marks(), |y, on| app.navigation.motion.switch(y, on));
        true
    }
}

#[cfg(test)]
mod tests;
