//! The list of interface languages.
use crate::{app::App, locale::Locale, settings};
use air_ui::widget::list::{Item, Line, List};

impl App {
    /// The languages in two columns, the current one marked. Chinese needs
    /// the CJK font and comes last, so without it the list just ends early.
    pub(crate) fn language_list(&self) -> List<'static, Locale> {
        let current = self.screen.prefs.locale;
        let items = Locale::ALL
            .into_iter()
            .filter(|locale| self.editors.cjk || !locale.chinese())
            .map(|locale| {
                let line = Line::Choice {
                    name: locale.name().to_owned(),
                    detail: "",
                    chosen: locale == current,
                };
                Item::new(line, locale)
            })
            .collect();
        List::new(settings::LIST_CELLS, items)
    }
}
