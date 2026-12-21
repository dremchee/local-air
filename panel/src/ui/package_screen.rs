//! Add-on screens of the panel. The [air-addon-ui] crate lays them out and
//! paints them, the same code as the SDK preview. The panel supplies the
//! current readings and the rasterized icons.
use super::*;
use crate::app::packages::{CarouselScreen, ScreenTap};
use air_addon_ui::{Host, Region, Shown, View};
use std::collections::BTreeMap;

pub(super) use air_addon_ui::{BODY, CAROUSEL_BODY};

/// Rasterized screen icons by package, file and size.
pub(super) type ScreenIcons = BTreeMap<(usize, String, u32), TextureHandle>;

/// The tap targets of the package screens as they were last painted.
pub(super) type ScreenTargets = std::cell::RefCell<BTreeMap<(usize, usize), Vec<Region>>>;

/// Screen icons that do not draw as SVG.
pub(super) fn icon_problems(package: &air_package::Package) -> Vec<air_package::Problem> {
    let mut problems = Vec::new();
    for screen in &package.screens {
        for (file, size, path) in screen.body.icons() {
            let Ok(bytes) = std::fs::read(package.dir.join(&file)) else {
                continue;
            };
            if let Err(error) = icons::rasterize_icon(&bytes, size as u32) {
                problems.push(air_package::Problem {
                    code: "bad_icon",
                    file: screen.file.clone(),
                    path,
                    message: format!("{file}: {error}"),
                });
            }
        }
    }
    problems
}

impl Egui {
    /// Rasterize the icons of every screen of the installed packages.
    pub(super) fn load_screen_icons(&mut self, app: &App) {
        self.screen_icons.clear();
        self.screen_targets.borrow_mut().clear();
        for (index, installed) in app.packages.installed.iter().enumerate() {
            for screen in &installed.package.screens {
                self.load_icons(index, &installed.package.dir, &screen.body);
            }
        }
    }

    fn load_icons(&mut self, package: usize, dir: &std::path::Path, body: &air_package::Node) {
        for (file, size, _) in body.icons() {
            let key = (package, file, size as u32);
            if self.screen_icons.contains_key(&key) {
                continue;
            }
            let bytes = std::fs::read(dir.join(&key.1)).unwrap_or_default();
            let Ok(pixels) = icons::rasterize_icon(&bytes, key.2) else {
                continue;
            };
            let size = [pixels.width() as usize, pixels.height() as usize];
            let image = egui::ColorImage::from_rgba_premultiplied(size, pixels.data());
            let options = egui::TextureOptions::LINEAR;
            let texture = self.ctx.load_texture("package-screen", image, options);
            self.screen_icons.insert(key, texture);
        }
    }

    /// Show another tree on a package screen, such as the next view of an
    /// add-on program. A tree the panel cannot draw leaves the current one.
    pub fn set_package_screen(
        &mut self,
        app: &mut App,
        at: CarouselScreen,
        body: air_package::Node,
    ) -> std::result::Result<(), Vec<air_package::Problem>> {
        self.ensure_fonts();
        let Some(installed) = app.packages.installed.get_mut(at.package) else {
            return Ok(());
        };
        let Some(screen) = installed.package.screens.get_mut(at.screen) else {
            return Ok(());
        };
        let before = std::mem::replace(&mut screen.body, body);
        let problems = self.package_problems(&installed.package);
        if !problems.is_empty() {
            installed.package.screens[at.screen].body = before;
            return Err(problems);
        }
        let package = &installed.package;
        self.load_icons(at.package, &package.dir, &package.screens[at.screen].body);
        Ok(())
    }

    /// The target of a tap on a package screen as the display shows it, with
    /// the point in the pixels of its canvas.
    pub fn package_target(&self, tap: ScreenTap) -> Option<(String, [f32; 2])> {
        let targets = self.screen_targets.borrow();
        let regions = targets.get(&(tap.at.package, tap.at.screen))?;
        air_addon_ui::hit(regions, tap.start.into(), tap.end.into())
            .map(|(id, point)| (id.to_owned(), point))
    }

    /// A package screen under the stock header with its title.
    pub(super) fn package_screen(
        &self,
        app: &App,
        p: &Painter,
        package: usize,
        screen: usize,
    ) -> bool {
        let Some(installed) = app.packages.installed.get(package) else {
            return false;
        };
        let Some(title) = installed.package.screens.get(screen).map(|s| &s.title) else {
            return false;
        };
        let russian = app.screen.prefs.locale == crate::locale::Locale::Ru;
        self.page_header(p, title.get(russian));
        self.screen_body(app, p, package, screen, BODY);
        true
    }

    /// A package screen of the home carousel, without its title.
    pub(super) fn carousel_screen(&self, app: &App, p: &Painter, place: usize) {
        if let Some(at) = app.packages.carousel().get(place) {
            self.screen_body(app, p, at.package, at.screen, CAROUSEL_BODY);
        }
    }

    fn screen_body(&self, app: &App, p: &Painter, package: usize, screen: usize, area: Rect) {
        let Some(installed) = app.packages.installed.get(package) else {
            return;
        };
        let regions = View {
            package: &installed.package,
            values: &installed.values,
            russian: app.screen.prefs.locale == crate::locale::Locale::Ru,
            host: &PanelHost {
                ui: self,
                app,
                package,
            },
        }
        .paint_screen(p, screen, area);
        self.screen_targets
            .borrow_mut()
            .insert((package, screen), regions);
    }
}

/// The current readings and the icons of one installed add-on.
struct PanelHost<'a> {
    ui: &'a Egui,
    app: &'a App,
    package: usize,
}

impl Host for PanelHost<'_> {
    fn reading(&self, key: &str) -> Option<Shown> {
        let i = crate::KEYS.iter().position(|k| *k == key)?;
        let prefs = &self.app.screen.prefs;
        let locale = prefs.locale;
        let value = &self.app.station.values[i];
        let bar = value
            .value
            .map(|v| quality::grade(crate::KEYS[i], v, prefs.units.china).0)
            .unwrap_or(color::READING_INACTIVE);
        Some(Shown {
            name: locale
                .text(crate::sensor::name(crate::SENSORS[i]))
                .to_owned(),
            subscript: crate::SENSORS[i].formula().map(|(_, sub)| sub),
            value: value.display.clone(),
            unit: prefs
                .units
                .localized_label(crate::SENSORS[i], locale)
                .to_owned(),
            bar,
        })
    }

    fn icon(&self, file: &str, size: u32) -> Option<egui::TextureId> {
        let key = (self.package, file.to_owned(), size);
        self.ui.screen_icons.get(&key).map(TextureHandle::id)
    }
}
