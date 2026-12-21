use crate::app::App;
use crate::locale::Locale;
use crate::ui::settings;
use crate::ui::*;
use air_ui::widget::list::{Item, Line, List};

#[cfg(test)]
impl Locale {
    pub(crate) fn slot(self) -> Rect {
        settings::cell(self as usize)
    }
}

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
impl Egui {
    pub(in crate::ui) fn language_page(&self, app: &App, p: &Painter) -> bool {
        if app.navigation.page != Page::Language {
            return false;
        }
        let current = app.screen.prefs.locale;
        if app.screen.prefs.setup_pending {
            self.guide_header(p, current.text(Key::ChooseLanguage), 1);
            air_ui::widget::footer::Action {
                text: current.text(Key::Next),
                kind: widgets::Button::Primary,
                enabled: true,
            }
            .paint(p, settings::FOOTER);
        } else {
            self.page_header(p, current.text(crate::locale::Key::Language));
        }
        app.language_list().paint(p, self.marks(), |_, _| 0.);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{screen::Preferences, touch::Pointer};
    #[test]
    fn language_changes_only_on_tap_and_rebuilds_grid() {
        let mut ui = Preview::new().unwrap();
        let mut pixels = vec![[0; 4]; SIDE * SIDE];
        ui.app.navigation.page = Page::Menu;
        ui.render(&mut pixels).unwrap();
        let en = pixels[120 * SIDE..].to_vec();
        ui.app.navigation.page = Page::Language;
        let ru = Locale::Ru.slot().center();
        ui.app.input(Pointer::Down(ru.into()));
        ui.app.input(Pointer::Up((ru + vec2(50., 0.)).into()));
        assert_eq!(ui.app.screen.prefs.locale, Locale::En);
        ui.app.input(Pointer::Down(ru.into()));
        ui.app.input(Pointer::Up(ru.into()));
        assert_eq!(ui.app.screen.prefs.locale, Locale::Ru);
        ui.app.navigation.page = Page::Menu;
        ui.render(&mut pixels).unwrap();
        assert_ne!(&pixels[120 * SIDE..], en.as_slice());
    }
    #[test]
    fn each_language_sits_in_its_slot() {
        let mut nav = App::default();
        for cjk in [false, true] {
            nav.editors.cjk = cjk;
            let list = nav.language_list();
            assert_eq!(list.items.len(), if cjk { 9 } else { 7 });
            for (index, item) in list.items.iter().enumerate() {
                let locale = item.action.unwrap();
                assert_eq!(list.row(index), locale.slot());
                let at = locale.slot().center();
                assert_eq!(list.tap(at, at), Some(&locale));
            }
        }
    }

    #[test]
    fn all_languages_roundtrip_and_missing_locale_defaults_to_english() {
        let mut profile = serde_json::to_value(Preferences::default()).unwrap();
        profile.as_object_mut().unwrap().remove("locale");
        let mut prefs: Preferences = serde_json::from_value(profile).unwrap();
        assert_eq!(prefs.locale, Locale::En);
        for l in Locale::ALL {
            prefs.locale = l;
            let stored = serde_json::to_value(prefs).unwrap();
            assert!(stored["locale"].is_string());
            assert_eq!(
                serde_json::from_value::<Preferences>(stored).unwrap(),
                prefs
            );
            for (key, _) in &menu::MENU {
                if l != Locale::Ru {
                    assert_ne!(l.text(*key), Locale::Ru.text(*key));
                }
            }
        }
    }
    #[test]
    fn translated_glyphs_are_available() {
        let mut ui = Preview::new().unwrap();
        ui.render(&mut vec![[0; 4]; SIDE * SIDE]).unwrap();
        let font = FontId::proportional(air_ui::text::LABEL);
        ui.egui.ctx.fonts_mut(|f| {
            let missing: std::collections::BTreeSet<_> = [
                include_str!("../../locale/mod.rs"),
                include_str!("../../locale/catalog.rs"),
            ]
            .into_iter()
            .flat_map(str::chars)
            .filter(|c| {
                !c.is_ascii()
                    && (ui.app.editors.cjk || (*c as u32) < 0x3000)
                    && !f.has_glyph(&font, *c)
            })
            .collect();
            assert!(missing.is_empty(), "{missing:?}");
        });
    }
}
