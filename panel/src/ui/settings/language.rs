use crate::locale::Locale;
use crate::settings::{self, GAP, INSET, RADIUS, SURFACE};
use crate::ui::*;

impl Locale {
    pub(crate) fn slot(self) -> Rect {
        settings::cell(self as usize)
    }
}
impl Egui {
    pub(in crate::ui) fn language_page(&self, p: &Painter) -> bool {
        if self.nav.page != Page::Language {
            return false;
        }
        let current = self.nav.screen.prefs.locale;
        if self.nav.screen.prefs.setup_pending {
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
        for locale in Locale::ALL {
            if locale.chinese() && !self.nav.cjk {
                continue;
            }
            let tile = locale.slot();
            p.rect_filled(tile, RADIUS, SURFACE);
            let left = tile.left() + INSET;
            let check_x = tile.right() - INSET - 32.;
            widgets::fit_label(
                p,
                left,
                tile.center().y,
                Align2::LEFT_CENTER,
                locale.name(),
                Color32::WHITE,
                check_x - GAP - left,
            );
            if current == locale {
                self.image(p, "checked", check_x, tile.center().y - 11.);
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{screen::Preferences, touch::Pointer};
    #[test]
    fn language_changes_only_on_tap_and_rebuilds_grid() {
        let mut ui = Egui::new().unwrap();
        let mut pixels = vec![[0; 4]; SIDE * SIDE];
        ui.nav.page = Page::Menu;
        ui.render(&mut pixels).unwrap();
        let en = pixels[120 * SIDE..].to_vec();
        ui.nav.page = Page::Language;
        let ru = Locale::Ru.slot().center();
        ui.nav.input(Pointer::Down(ru));
        ui.nav.input(Pointer::Up(ru + vec2(50., 0.)));
        assert_eq!(ui.nav.screen.prefs.locale, Locale::En);
        ui.nav.input(Pointer::Down(ru));
        ui.nav.input(Pointer::Up(ru));
        assert_eq!(ui.nav.screen.prefs.locale, Locale::Ru);
        ui.nav.page = Page::Menu;
        ui.render(&mut pixels).unwrap();
        assert_ne!(&pixels[120 * SIDE..], en.as_slice());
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
        let mut ui = Egui::new().unwrap();
        ui.render(&mut vec![[0; 4]; SIDE * SIDE]).unwrap();
        let font = FontId::proportional(air_ui::text::LABEL);
        ui.ctx.fonts_mut(|f| {
            let missing: std::collections::BTreeSet<_> = [
                include_str!("../../locale/mod.rs"),
                include_str!("../../locale/catalog.rs"),
            ]
            .into_iter()
            .flat_map(str::chars)
            .filter(|c| {
                !c.is_ascii() && (ui.nav.cjk || (*c as u32) < 0x3000) && !f.has_glyph(&font, *c)
            })
            .collect();
            assert!(missing.is_empty(), "{missing:?}");
        });
    }
}
