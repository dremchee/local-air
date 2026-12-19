use crate::locale::Key;
use crate::ui::widgets::{fit_font, fit_label};
use crate::ui::*;

const ROW: f32 = settings::HEIGHT;

impl Egui {
    pub(in crate::ui) fn about_page(&self, p: &Painter) -> bool {
        if let Page::Diagnostics(view) = self.nav.page {
            self.diagnostic_page(p, view);
            return true;
        }
        if self.nav.page != Page::About {
            return false;
        }
        let locale = self.nav.screen.prefs.locale;
        let header = &self.fixed_header();
        self.page_header(header, locale.text(Key::About));

        // AboutPage.qml uses a 600-wide list with 200-wide keys, a 5 px
        // RowLayout gap and a 30 px inset on the value side.
        // Only the supported S8 configuration passes the installer's co2_type check.
        // Keep private device identifiers out of the panel and preview.
        let info = &self.nav.about;
        let rows = [
            (Key::DeviceName, "Qingping Air Monitor"),
            (Key::Model, "CGS1"),
            (
                Key::Version,
                concat!("Local Air ", env!("CARGO_PKG_VERSION")),
            ),
            (Key::Co2Sensor, "Senseair S8"),
            (Key::System, info.system.as_str()),
            (Key::Processor, "Rockchip RK3128"),
            (Key::Screen, info.resolution.as_str()),
            (
                Key::Manufacturer,
                "Qingping Technology\n(Beijing) Co., Ltd.",
            ),
        ];
        let scroll = self.nav.scroll.round();
        let footer = settings::FOOTER;
        let body = &self.scrolling_body(p, settings::LIST);
        let mut top = settings::TOP - scroll;
        for (i, (key, value)) in rows.iter().enumerate() {
            let font = match value.split_once('\n') {
                Some((first, _)) => fit_font(body, first, 30., 365.),
                None => FontId::proportional(30.),
            };
            let galley = body.layout((*value).to_owned(), font, Color32::WHITE, 365.);
            let height = ROW + (galley.size().y.ceil() - 35.).max(0.);
            let center = top + height / 2.;
            fit_label(
                body,
                60.,
                center,
                Align2::LEFT_CENTER,
                locale.text(*key),
                Color32::from_white_alpha(128),
                200.,
            );
            body.galley(
                pos2(295., center - 1. - galley.size().y / 2.),
                galley,
                Color32::WHITE,
            );
            top += height;
            if i + 1 < rows.len() {
                body.rect_filled(
                    Rect::from_min_size(pos2(60., top - 2.), vec2(600., 2.)),
                    1.,
                    Color32::from_white_alpha(51),
                );
            }
        }
        let end = settings::FOOTER_EDGE;
        info.max_scroll.set((top + scroll - end).max(0.));
        self.fade_under_header(body, settings::TOP, scroll);
        self.fade_above_footer(body, end, info.max_scroll.get() - scroll);
        self.scroll_indicator(p, end);
        widgets::Button::Secondary.paint(header, footer, locale.text(Key::Diagnostics), true);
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
        ui.nav.page = Page::About;
        let mut pixels = vec![[0; 4]; SIDE * SIDE];
        for language in Locale::ALL {
            if language.chinese() && !ui.nav.cjk {
                continue;
            }
            ui.nav.scroll = 0.;
            ui.nav.screen.prefs.locale = language;
            ui.render(&mut pixels).unwrap();
            let bg = pixels[0];
            assert!(pixels[120 * SIDE..690 * SIDE]
                .iter()
                .any(|pixel| *pixel != bg));
            let before = pixels.clone();
            let limit = ui.nav.vertical_limit();
            assert!(limit > 0.);
            ui.nav.input(Pointer::Down(settings::FOOTER.center()));
            ui.nav.input(Pointer::Up(pos2(320., 140.)));
            assert_eq!(ui.nav.scroll, 0.);
            assert_eq!(ui.nav.page, Page::About);
            ui.nav.input(Pointer::Down(pos2(320., 590.)));
            ui.nav.input(Pointer::Up(pos2(320., 140.)));
            assert_eq!(ui.nav.scroll, limit);
            ui.render(&mut pixels).unwrap();
            assert_eq!(ui.nav.vertical_limit(), limit);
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
