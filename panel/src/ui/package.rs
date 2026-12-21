//! Pages of extension packages, built from their checked descriptions with
//! the same components as the stock pages. See `EXTENSIONS.md`.
use super::*;
use air_package::{Kind, Package, Value as Setting};
use air_ui::widget::list::{Item, Line, List};

/// The settings page of a package: a switch for each toggle and a row with
/// the current value for every other setting. A tap gives the setting's
/// index. `values` holds one value per setting.
pub(crate) fn settings_list<'a>(
    package: &'a Package,
    values: &[Setting],
    russian: bool,
) -> List<'a, usize> {
    let items = package
        .settings
        .items
        .iter()
        .zip(values)
        .enumerate()
        .map(|(index, (setting, value))| {
            let name = setting.label.get(russian);
            let line = match (&setting.kind, value) {
                (Kind::Toggle { .. }, &Setting::Toggle(on)) => Line::Switch {
                    name,
                    on,
                    available: true,
                },
                _ => Line::Link {
                    name,
                    value: setting.show(value, russian),
                },
            };
            Item::new(line, index)
        })
        .collect();
    List::new(settings::LIST_ROWS, items).scrolled(settings::LIST, 0.)
}

impl Egui {
    fn package_settings(&self, p: &Painter, package: &Package, values: &[Setting]) {
        let russian = self.nav.screen.prefs.locale == crate::locale::Locale::Ru;
        self.page_header(p, package.manifest.name.get(russian));
        let body = self.scrolling_body(p, settings::LIST);
        settings_list(package, values, russian)
            .paint(&body, self.marks(), |y, on| self.nav.motion.switch(y, on));
    }

    /// Strings of `package` with characters the panel's fonts cannot draw,
    /// such as a subscript or, without the CJK font, Chinese.
    pub fn package_glyphs(&mut self, package: &Package) -> Vec<air_package::Problem> {
        // The fonts are set up by the first frame. It goes through the
        // renderer, so the font texture it creates is not lost.
        self.raster_strip(&mut [PANEL_BACKGROUND; SIDE], |_, _| {});
        let font = FontId::proportional(air_ui::text::LABEL);
        self.ctx.fonts_mut(|fonts| {
            package
                .visible_texts()
                .into_iter()
                .filter_map(|(file, path, text)| {
                    let mut missing: Vec<char> = text
                        .chars()
                        .filter(|c| !c.is_whitespace() && !fonts.has_glyph(&font, *c))
                        .collect();
                    missing.dedup();
                    (!missing.is_empty()).then(|| air_package::Problem {
                        code: "missing_glyph",
                        file,
                        path,
                        message: format!(
                            "the panel cannot draw {}",
                            missing.into_iter().collect::<String>()
                        ),
                    })
                })
                .collect()
        })
    }

    /// Paint the settings page of `package` into a whole frame, for the
    /// preview.
    pub fn package_settings_frame(
        &mut self,
        package: &Package,
        values: &[Setting],
        pixels: &mut [Pixel],
    ) {
        pixels.fill(PANEL_BACKGROUND);
        self.raster_strip(pixels, |ui, p| ui.package_settings(p, package, values));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn rooms() -> Package {
        Package::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../packages/rooms")).unwrap()
    }

    #[test]
    fn the_settings_page_has_a_row_per_setting() {
        let package = rooms();
        let values: Vec<_> = package
            .settings
            .items
            .iter()
            .map(|s| s.default_value())
            .collect();
        let list = settings_list(&package, &values, true);
        assert_eq!(list.items.len(), 5);
        assert_eq!(
            list.items[0].line,
            Line::Switch {
                name: "Компактный вид",
                on: false,
                available: true
            }
        );
        assert_eq!(
            list.items[2].line,
            Line::Link {
                name: "Порог CO2",
                value: "1000 ppm".into()
            }
        );
        // Every row answers its own taps, the switch only on the switch.
        let row = list.row(3).center();
        assert_eq!(list.tap(row, row), Some(&3));
        let row = list.row(0).center();
        assert_eq!(list.tap(row, row), None);
    }

    #[test]
    fn characters_without_a_glyph_are_reported() {
        let mut package = rooms();
        package.settings.items[2].label.en = "CO₂ alert".into();
        let mut ui = Egui::new().unwrap();
        let problems = ui.package_glyphs(&package);
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].code, "missing_glyph");
        assert_eq!(problems[0].path, "/items/2/label/en");
        assert_eq!(problems[0].message, "the panel cannot draw ₂");
        assert!(ui.package_glyphs(&rooms()).is_empty());
        // Checking first leaves the page painting as usual.
        let values: Vec<_> = package
            .settings
            .items
            .iter()
            .map(|s| s.default_value())
            .collect();
        let mut pixels = vec![[0; 4]; SIDE * SIDE];
        ui.package_settings_frame(&rooms(), &values, &mut pixels);
        let mut fresh = Egui::new().unwrap();
        let mut expected = vec![[0; 4]; SIDE * SIDE];
        fresh.package_settings_frame(&rooms(), &values, &mut expected);
        assert!(pixels == expected);
    }

    #[test]
    fn the_preview_paints_the_page() {
        let package = rooms();
        let values: Vec<_> = package
            .settings
            .items
            .iter()
            .map(|s| s.default_value())
            .collect();
        let mut ui = Egui::new().unwrap();
        let mut pixels = vec![[0; 4]; SIDE * SIDE];
        ui.package_settings_frame(&package, &values, &mut pixels);
        // The first row is a switch without a tile; the second one has it.
        let tile = settings::row(1).left_top() + vec2(10., 40.);
        let [b, g, r, _] = pixels[tile.y as usize * SIDE + tile.x as usize];
        assert_eq!(Color32::from_rgb(r, g, b), settings::SURFACE);
    }
}
