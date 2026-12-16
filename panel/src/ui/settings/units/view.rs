use crate::locale::Key;
use crate::settings::{self, INSET, LEFT, MUTED, WIDTH};
use crate::ui::widgets::fit_label;
use crate::ui::*;
use crate::units::{View, VocUnit};

impl Egui {
    pub(in crate::ui) fn units_page(&self, p: &Painter) -> bool {
        let Page::Units(view) = self.nav.page else {
            return false;
        };
        let units = self.nav.screen.prefs.units;
        let locale = self.nav.screen.prefs.locale;
        let title = match view {
            View::Main => Key::Units,
            View::Standard | View::HistoryStandard => Key::AirStandard,
            View::Temperature => Key::Temperature,
            View::Tvoc => Key::Tvoc,
        };
        self.image(p, "back", 30., 30.);
        fit_label(
            p,
            130.,
            60.,
            Align2::LEFT_CENTER,
            locale.text(title),
            Color32::WHITE,
            560.,
        );
        match view {
            View::Main => {
                self.option(
                    p,
                    settings::top(0),
                    locale.text(Key::Temperature),
                    units.label(4),
                    None,
                );
                self.option(p, settings::top(1), "tVOC", units.label(1), None);
            }
            View::Standard | View::HistoryStandard => {
                self.option(
                    p,
                    settings::top(0),
                    locale.text(Key::ChinaStandard),
                    "",
                    Some(units.china),
                );
                self.option(
                    p,
                    settings::top(1),
                    locale.text(Key::UsStandard),
                    "",
                    Some(!units.china),
                );
                let notice = p.layout(
                    locale.text(Key::AirStandardNote).to_owned(),
                    FontId::proportional(26.),
                    MUTED,
                    WIDTH - 2. * INSET,
                );
                p.galley(pos2(LEFT + INSET, settings::top(2)), notice, MUTED);
            }
            View::Temperature => {
                self.option(p, settings::top(0), "°C", "", Some(!units.fahrenheit));
                self.option(p, settings::top(1), "°F", "", Some(units.fahrenheit));
            }
            View::Tvoc => {
                for (i, unit) in VocUnit::OPTIONS.iter().enumerate() {
                    self.option(
                        p,
                        settings::top(i),
                        unit.label(),
                        "",
                        Some(*unit == units.tvoc),
                    );
                }
            }
        }
        true
    }
}
