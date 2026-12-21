use crate::locale::Key;
use crate::ui::*;
use air_ui::widget::Table;

impl Egui {
    pub(in crate::ui) fn about_page(&self, p: &Painter) -> bool {
        if let Page::Diagnostics(view) = self.app.navigation.page {
            self.diagnostic_page(p, view);
            return true;
        }
        if self.app.navigation.page != Page::About {
            return false;
        }
        let locale = self.app.screen.prefs.locale;
        let header = &self.fixed_header();
        self.page_header(header, locale.text(Key::About));

        // Keep private device identifiers out of the panel and preview.
        let info = &self.app.about;
        let rows = [
            (Key::DeviceName, "Qingping Air Monitor"),
            (Key::Model, "CGS1"),
            (
                Key::Version,
                concat!("Local Air ", env!("CARGO_PKG_VERSION")),
            ),
            (Key::Co2Sensor, info.co2),
            (Key::System, info.system.as_str()),
            (Key::Processor, "Rockchip RK3128"),
            (Key::Screen, info.resolution.as_str()),
            (
                Key::Manufacturer,
                "Qingping Technology\n(Beijing) Co., Ltd.",
            ),
        ];
        let scroll = self.app.visual_scroll();
        let footer = settings::FOOTER;
        let body = &self.scrolling_body(p, settings::LIST);
        let rows = rows.map(|(key, value)| (locale.text(key), value));
        let top = Table { rows: &rows }.paint(body, settings::TOP - scroll);
        let end = settings::FOOTER_EDGE;
        info.max_scroll.set((top + scroll - end).max(0.));
        self.fade_under_header(body, settings::TOP, scroll);
        self.fade_above_footer(body, end, info.max_scroll.get() - scroll);
        self.scroll_indicator(p, end);
        air_ui::widget::footer::Action {
            text: locale.text(Key::Diagnostics),
            kind: widgets::Button::Secondary,
            enabled: true,
        }
        .paint(header, footer);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::locale::Locale;
    #[test]
    fn about_table_scrolls_between_fixed_controls() {
        use crate::touch::Pointer;
        let mut ui = Egui::new().unwrap();
        ui.app.navigation.page = Page::About;
        let mut pixels = vec![[0; 4]; SIDE * SIDE];
        for language in Locale::ALL {
            if language.chinese() && !ui.app.editors.cjk {
                continue;
            }
            ui.app.navigation.scroll = 0.;
            ui.app.screen.prefs.locale = language;
            ui.render(&mut pixels).unwrap();
            let bg = pixels[0];
            assert!(pixels[120 * SIDE..690 * SIDE]
                .iter()
                .any(|pixel| *pixel != bg));
            let before = pixels.clone();
            let limit = ui.app.vertical_limit();
            assert!(limit > 0.);
            ui.app.input(Pointer::Down(settings::FOOTER.center()));
            ui.app.input(Pointer::Up(pos2(320., 140.)));
            assert_eq!(ui.app.navigation.scroll, 0.);
            assert_eq!(ui.app.navigation.page, Page::About);
            ui.app.input(Pointer::Down(pos2(320., 590.)));
            ui.app.input(Pointer::Up(pos2(320., 140.)));
            assert_eq!(ui.app.navigation.scroll, limit);
            ui.render(&mut pixels).unwrap();
            assert_eq!(ui.app.vertical_limit(), limit);
            // The body is visible through the shadow beneath the fixed title.
            let header = ..100 * SIDE;
            assert!(before[header]
                .iter()
                .zip(&pixels)
                .all(|(a, b)| (*a == [255; 4]) == (*b == [255; 4])));
            assert!(before[header] != pixels[header]);
            assert!(before[620 * SIDE..700 * SIDE] == pixels[620 * SIDE..700 * SIDE]);
            assert!(before[150 * SIDE..580 * SIDE] != pixels[150 * SIDE..580 * SIDE]);
            assert!(pixels[600 * SIDE..620 * SIDE]
                .iter()
                .all(|pixel| *pixel == bg));
            assert!(pixels[700 * SIDE..].iter().all(|pixel| *pixel == bg));
        }
    }
}
