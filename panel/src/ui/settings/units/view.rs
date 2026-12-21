use crate::locale::Key;
use crate::ui::settings::{self, INSET, LEFT, MUTED, WIDTH};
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
        self.page_header(p, locale.text(title));
        crate::units::list(view, &units, locale)
            .paint(p, self.marks(), |y, on| app.navigation.motion.switch(y, on));
        if matches!(view, View::Standard | View::HistoryStandard) {
            typography::NOTE
                .layout(
                    p,
                    locale.text(Key::AirStandardNote),
                    WIDTH - 2. * INSET,
                    MUTED,
                )
                .paint(p, pos2(LEFT + INSET, settings::top(2)));
        }
        true
    }
}
