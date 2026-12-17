use crate::locale::Key;
use crate::ui::widgets::{fit_font, fit_label, label};
use crate::ui::*;

// Wider than the stock 60 px rows. The two-line build row still ends above
// the bottom inset: 120 + 7 * ROW + TALL_ROW <= 690.
const ROW: f32 = 65.;
const TALL_ROW: f32 = 110.;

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
        self.image(p, "back", 30., 30.);
        label(
            p,
            130.,
            60.,
            Align2::LEFT_CENTER,
            locale.text(Key::About),
            Color32::WHITE,
        );

        // AboutPage.qml uses a 600-wide list with 200-wide keys, a 5 px
        // RowLayout gap and a 30 px inset on the value side.
        let build = self
            .nav
            .update
            .ids()
            .map(|(station, panel)| format!("{} · {panel}\nlocal-air · {station}", super::APP));
        let rows = self
            .nav
            .about
            .rows(locale, build.as_deref().unwrap_or(super::APP));
        let mut top = 120.;
        for (i, (key, value)) in rows.iter().enumerate() {
            let font = match value.split_once('\n') {
                Some((first, _)) => fit_font(p, first, 30., 365.),
                None => FontId::proportional(30.),
            };
            let galley = p.layout((*value).to_owned(), font, Color32::WHITE, 365.);
            let height = if galley.rows.len() > 1 { TALL_ROW } else { ROW };
            let center = top + height / 2.;
            fit_label(
                p,
                60.,
                center,
                Align2::LEFT_CENTER,
                key,
                Color32::from_white_alpha(128),
                200.,
            );
            p.galley(
                pos2(295., center - 1. - galley.size().y / 2.),
                galley,
                Color32::WHITE,
            );
            top += height;
            if i + 1 < rows.len() {
                p.rect_filled(
                    Rect::from_min_size(pos2(60., top - 2.), vec2(600., 2.)),
                    1.,
                    Color32::from_white_alpha(51),
                );
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::locale::Locale;
    #[test]
    fn about_table_fits_the_original_viewport() {
        assert!(120. + 7. * ROW + TALL_ROW <= 690.);
        let mut ui = Egui::new().unwrap();
        ui.nav.page = Page::About;
        let mut pixels = vec![[0; 4]; SIDE * SIDE];
        for language in Locale::ALL {
            if language.chinese() && !ui.nav.cjk {
                continue;
            }
            ui.nav.screen.prefs.locale = language;
            ui.render(&mut pixels).unwrap();
            let bg = pixels[0];
            assert!(pixels[120 * SIDE..690 * SIDE]
                .iter()
                .any(|pixel| *pixel != bg));
            assert!(pixels[690 * SIDE..].iter().all(|pixel| *pixel == bg));
        }
    }
}
