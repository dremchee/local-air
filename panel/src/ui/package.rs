//! Pages of extension packages, built from their checked descriptions with
//! the same components as the stock pages. See `EXTENSIONS.md`.
use super::*;
use crate::app::packages::pages::{settings_list, STEPPERS, STEPPER_RADIUS};
use air_package::{Kind, Package, Value as Setting};
use air_ui::widget::list::List;
use air_ui::widget::quick;

/// Every quick button icon must draw as an SVG.
fn package_icon_problems(package: &Package) -> Vec<air_package::Problem> {
    package
        .manifest
        .quick
        .iter()
        .enumerate()
        .filter_map(|(index, quick)| {
            let bytes = std::fs::read(package.dir.join(&quick.icon)).ok()?;
            let error = icons::rasterize_icon(&bytes, quick::ICON as u32).err()?;
            Some(air_package::Problem {
                code: "bad_icon",
                file: "manifest.json".into(),
                path: format!("/quick/{index}/icon"),
                message: format!("{}: {error}", quick.icon),
            })
        })
        .collect()
}

impl Egui {
    /// Load the packages in the directories of `root`. A package whose text
    /// the panel cannot draw is refused like any other problem.
    pub fn load_packages(&mut self, app: &mut App, root: &std::path::Path) {
        self.set_packages(app, crate::app::packages::Registry::scan(root));
    }

    /// Load the packages in `root` with their values stored in `store`.
    pub fn install_packages(
        &mut self,
        app: &mut App,
        root: &std::path::Path,
        store: &std::path::Path,
    ) {
        let mut registry = crate::app::packages::Registry::scan(root);
        registry.store_in(store);
        self.set_packages(app, registry);
    }

    /// Scan the packages again when they changed. Pages of a package
    /// return to the Add-ons page, since its place in the list may move.
    pub fn reload_packages(&mut self, app: &mut App) -> bool {
        if !std::mem::take(&mut app.packages.reload) {
            return false;
        }
        let Some(registry) = app.packages.rescan() else {
            return false;
        };
        self.replace_packages(app, registry);
        true
    }

    /// Show other packages in place of the loaded ones, such as a rescan
    /// or an add-on edited in the desktop emulator.
    pub fn replace_packages(&mut self, app: &mut App, registry: crate::app::packages::Registry) {
        if matches!(
            app.navigation.page,
            Page::PackageSettings(_)
                | Page::PackageChoice(..)
                | Page::PackageNumber(..)
                | Page::PackageTime(..)
                | Page::PackageText(..)
                | Page::PackageScreen(..)
                | Page::HomeScreens
        ) {
            app.navigation.page = Page::Addons;
            app.navigation.scroll = 0.;
        }
        self.set_packages(app, registry);
        if app.navigation.page == Page::Addons && app.packages.is_empty() {
            app.navigation.page = Page::Menu;
        }
    }

    /// What the panel cannot draw in a checked package. The fonts must be
    /// loaded.
    pub fn package_problems(&self, package: &Package) -> Vec<air_package::Problem> {
        drawing_problems(&self.ctx, package)
    }

    pub fn set_packages(&mut self, app: &mut App, mut registry: crate::app::packages::Registry) {
        self.ensure_fonts();
        let mut index = 0;
        while index < registry.installed.len() {
            let problems = self.package_problems(&registry.installed[index].package);
            if problems.is_empty() {
                index += 1;
            } else {
                registry.fail(index, problems);
            }
        }
        self.package_icons = registry
            .quick_buttons()
            .into_iter()
            .map(|button| {
                let package = &registry.installed[button.package].package;
                let path = package
                    .dir
                    .join(&package.manifest.quick[button.button].icon);
                let bytes = std::fs::read(path).unwrap_or_default();
                [quick::ICON, quick::ICON_ON].map(|side| {
                    let pixels = icons::rasterize_icon(&bytes, side as u32)
                        .expect("checked by package_icon_problems");
                    let size = [pixels.width() as usize, pixels.height() as usize];
                    let image = egui::ColorImage::from_rgba_premultiplied(size, pixels.data());
                    self.ctx
                        .load_texture("package", image, egui::TextureOptions::LINEAR)
                })
            })
            .collect();
        app.packages = registry;
        self.load_screen_icons(app);
        // A carousel screen that is gone leaves for the readings.
        if let Page::Carousel(place) = app.navigation.page {
            if place >= app.packages.carousel_len() {
                app.navigation.page = Page::Sensors;
                app.navigation.motion.cancel();
            }
        }
    }

    /// The quick panel with package buttons: Wi-Fi, brightness and
    /// Settings first, then the package switches, on the air-ui grid.
    pub(in crate::ui) fn package_quick_buttons(&self, app: &App, p: &Painter, dx: f32) -> bool {
        let Some(centers) = app.quick_centers() else {
            return false;
        };
        let wifi = if app.connectivity.link.link == Link::NoAddress {
            "quick-wifi-alert"
        } else {
            "quick-wifi"
        };
        for (name, center) in [(wifi, centers[0]), ("quick-settings", centers[2])] {
            let size = self.icons[name].size_vec2();
            let at = Pos2::from(center) + vec2(dx, 0.) - size / 2.;
            self.image(p, name, at.x.round(), at.y.round());
        }
        self.quick_light(app, p, dx, false);
        let buttons = app.packages.quick_buttons();
        for ((button, center), textures) in
            buttons.iter().zip(&centers[3..]).zip(&self.package_icons)
        {
            let on = app.packages.quick_on(*button);
            let texture = &textures[usize::from(on)];
            quick::QuickButton {
                icon: air_ui::icon::Icon {
                    texture: texture.id(),
                    size: texture.size_vec2(),
                    tint: Color32::WHITE,
                },
                on: app.packages.quick_switch(*button).then_some(on),
            }
            .paint(p, Pos2::from(*center) + vec2(dx, 0.));
        }
        true
    }

    pub(in crate::ui) fn package_page(&self, app: &App, p: &Painter) -> bool {
        let scroll = app.visual_scroll();
        match app.navigation.page {
            Page::Addons => self.list_page(
                app,
                p,
                app.screen.prefs.locale.text(Key::Addons),
                app.addons_list(scroll),
                app.addons_max_scroll(),
            ),
            Page::HomeScreens => self.list_page(
                app,
                p,
                app.screen.prefs.locale.text(Key::HomeScreens),
                app.home_screens_list(scroll),
                app.home_screens_max_scroll(),
            ),
            Page::PackageSettings(index) => {
                let Some(installed) = app.packages.installed.get(usize::from(index)) else {
                    return false;
                };
                let russian = app.russian();
                self.list_page(
                    app,
                    p,
                    installed.package.manifest.name.get(russian),
                    settings_list(&installed.package, &installed.values, russian, scroll),
                    app.package_max_scroll(index),
                );
            }
            Page::PackageChoice(package, setting) => {
                let Some(list) = app.choice_list(package, setting, scroll) else {
                    return false;
                };
                let installed = &app.packages.installed[usize::from(package)];
                let label = &installed.package.settings.items[usize::from(setting)].label;
                self.list_page(
                    app,
                    p,
                    label.get(app.russian()),
                    list,
                    app.choice_max_scroll(package, setting),
                );
            }
            Page::PackageScreen(package, screen) => {
                return self.package_screen(app, p, usize::from(package), usize::from(screen));
            }
            Page::PackageText(package, setting) => {
                let Some(schema) = app.text_setting(package, setting) else {
                    return false;
                };
                self.text_page(app, p, schema);
            }
            Page::PackageNumber(package, setting) => {
                let Some((schema, value)) = app.number_setting(package, setting) else {
                    return false;
                };
                self.number_page(app, p, schema, value);
            }
            _ => return false,
        }
        true
    }

    /// A text setting on the stock keyboard, with the setting's label as
    /// the placeholder and the character count as the hint.
    fn text_page(&self, app: &App, p: &Painter, schema: &air_package::Setting) {
        let Kind::Text { max, .. } = schema.kind else {
            return;
        };
        let locale = app.screen.prefs.locale;
        let label = schema.label.get(app.russian());
        air_ui::widget::Header::new(label, self.icon("back"))
            .width(458.)
            .paint(p);
        let keyboard = &app.editors.package_keyboard;
        let count = keyboard.text().chars().count();
        self.input_keyboard(
            app,
            p,
            keyboard,
            false,
            label,
            locale.text(Key::Ok),
            count <= max,
        );
        p.text(
            pos2(360., 232.),
            Align2::CENTER_CENTER,
            format!("{count} / {max}"),
            FontId::proportional(24.),
            color::MUTED,
        );
    }

    /// A number setting: its value between minus and plus buttons, and the
    /// range under it. Each tap applies and stores the value at once.
    fn number_page(&self, app: &App, p: &Painter, schema: &air_package::Setting, value: &Setting) {
        let Kind::Number { min, max, unit, .. } = &schema.kind else {
            return;
        };
        let russian = app.russian();
        self.page_header(p, schema.label.get(russian));
        let text = schema.number(value).unwrap_or_default();
        let center = STEPPERS[0].1.y;
        p.text(
            pos2(360., center),
            Align2::CENTER_CENTER,
            &text,
            widgets::fit_font(p, &text, 72., 300.),
            Color32::WHITE,
        );
        if let Some(unit) = unit {
            p.text(
                pos2(360., center + 62.),
                Align2::CENTER_CENTER,
                unit,
                FontId::proportional(30.),
                color::MUTED,
            );
        }
        for (steps, at) in STEPPERS {
            let at = Pos2::from(at);
            let enabled = schema
                .stepped(value, steps)
                .is_some_and(|next| next != *value);
            let ink = if enabled {
                Color32::WHITE
            } else {
                color::MUTED
            };
            p.circle_filled(at, STEPPER_RADIUS, color::SURFACE);
            let stroke = egui::Stroke::new(4_f32, ink);
            p.line_segment([at - vec2(18., 0.), at + vec2(18., 0.)], stroke);
            if steps > 0 {
                p.line_segment([at - vec2(0., 18.), at + vec2(0., 18.)], stroke);
            }
        }
        let shown = |number: f64| schema.number(&Setting::Number(number)).unwrap_or_default();
        let range = format!("{} – {}", shown(*min), shown(*max));
        p.text(
            pos2(360., 520.),
            Align2::CENTER_CENTER,
            &range,
            FontId::proportional(28.),
            color::MUTED,
        );
    }

    /// A page of one scrolling list under a fixed header.
    fn list_page<A>(&self, app: &App, p: &Painter, title: &str, list: List<'_, A>, max: f32) {
        let header = &self.fixed_header();
        self.page_header(header, title);
        let body = self.scrolling_body(p, settings::LIST);
        list.paint(&body, self.marks(), |y, on| {
            app.navigation.motion.switch(y, on)
        });
        let scroll = app.visual_scroll();
        self.fade_under_header(&body, settings::TOP, scroll);
        if max > 0. {
            widgets::list_scrollbar(p, settings::LIST, app.navigation.scroll, max);
        }
    }

    /// Strings of `package` with characters the panel's fonts cannot draw,
    /// such as a subscript or, without the CJK font, Chinese.
    pub fn package_glyphs(&mut self, package: &Package) -> Vec<air_package::Problem> {
        self.ensure_fonts();
        glyph_problems(&self.ctx, package)
    }

    /// The fonts are set up by the first pass. It goes through the renderer,
    /// so the font texture it creates is not lost.
    pub(super) fn ensure_fonts(&mut self) {
        if self.ctx.cumulative_pass_nr() == 0 {
            self.raster_strip(&mut [PANEL_BACKGROUND; SIDE], |_, _| {});
        }
    }

    /// A check of what only the panel can tell about an add-on: text its
    /// fonts cannot draw and icons that do not draw. The web installer runs
    /// it on a staged add-on before it replaces the installed one.
    pub fn package_check(&mut self) -> impl Fn(&Package) -> Vec<air_package::Problem> + 'static {
        self.ensure_fonts();
        let ctx = self.ctx.clone();
        move |package| drawing_problems(&ctx, package)
    }
}

fn glyph_problems(ctx: &egui::Context, package: &Package) -> Vec<air_package::Problem> {
    let font = FontId::proportional(air_ui::text::LABEL);
    ctx.fonts_mut(|fonts| {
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

/// Every problem the schema check cannot see.
fn drawing_problems(ctx: &egui::Context, package: &Package) -> Vec<air_package::Problem> {
    let mut problems = glyph_problems(ctx, package);
    problems.extend(package_icon_problems(package));
    problems.extend(package_screen::icon_problems(package));
    problems
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::packages::{pages::PackageRow, Registry},
        nav::menu_tap,
        touch::Pointer,
        wifi::KeyboardKey,
    };
    use air_ui::widget::list::Line;
    use std::path::Path;

    fn rooms() -> Package {
        Package::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../sdk/examples/rooms")).unwrap()
    }

    fn tap(ui: &mut Preview, at: impl Into<crate::input::geometry::Point>) {
        let at = at.into();
        ui.app.input(Pointer::Down(at));
        ui.app.input(Pointer::Up(at));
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
        let list = settings_list(&package, &values, true, 0.);
        assert_eq!(list.items.len(), 6);
        assert_eq!(
            list.items[0].line,
            Line::Link {
                name: "Климат",
                value: String::new()
            }
        );
        assert_eq!(list.items[0].action, Some(PackageRow::Screen(0)));
        let list = settings_list(&package, &values, true, settings::PITCH);
        assert_eq!(
            list.items[1].line,
            Line::Switch {
                name: "Компактный вид",
                on: false,
                available: true
            }
        );
        assert_eq!(
            list.items[3].line,
            Line::Link {
                name: "Порог CO2",
                value: "1000 ppm".into()
            }
        );
        // Every row answers its own taps, the switch only on the switch.
        let row = list.row(4).center();
        assert_eq!(list.tap(row, row), Some(&PackageRow::Setting(3)));
        let row = list.row(1).center();
        assert_eq!(list.tap(row, row), None);
    }

    #[test]
    fn the_menu_opens_a_package_and_its_switch_flips() {
        let mut ui = Preview::new().unwrap();
        ui.egui
            .set_packages(&mut ui.app, Registry::load([rooms().dir]));
        ui.app.navigation.page = Page::Menu;
        let (scroll, at) = menu_tap(Page::Addons).unwrap();
        ui.app.navigation.scroll = scroll;
        tap(&mut ui, at);
        assert_eq!(ui.app.navigation.page, Page::Addons);
        assert_eq!(ui.app.navigation.scroll, 0.);
        // The home screens come first, then the package.
        tap(&mut ui, settings::row(1).center());
        assert_eq!(ui.app.navigation.page, Page::PackageSettings(0));
        // The screen comes first, then the settings.
        let setting = |index: usize| settings::row(index + 1);
        tap(&mut ui, settings::row(0).center());
        assert_eq!(ui.app.navigation.page, Page::PackageScreen(0, 0));
        tap(&mut ui, crate::nav::BACK.center());
        assert_eq!(ui.app.navigation.page, Page::PackageSettings(0));
        let switch = setting(0).right_center() - vec2(60., 0.);
        tap(&mut ui, switch);
        assert_eq!(
            ui.app.packages.installed[0].values[0],
            Setting::Toggle(true)
        );
        // A choice opens its options, and picking one returns.
        tap(&mut ui, setting(1).center());
        assert_eq!(ui.app.navigation.page, Page::PackageChoice(0, 1));
        tap(&mut ui, settings::row(2).center());
        assert_eq!(ui.app.navigation.page, Page::PackageSettings(0));
        assert_eq!(ui.app.packages.installed[0].values[1], Setting::Choice(2));
        tap(&mut ui, setting(1).center());
        tap(&mut ui, crate::nav::BACK.center());
        assert_eq!(ui.app.navigation.page, Page::PackageSettings(0));
        assert_eq!(ui.app.packages.installed[0].values[1], Setting::Choice(2));
        // A number opens its page, where minus and plus step it.
        tap(&mut ui, setting(2).center());
        assert_eq!(ui.app.navigation.page, Page::PackageNumber(0, 2));
        let [(_, minus), (_, plus)] = STEPPERS;
        tap(&mut ui, plus);
        tap(&mut ui, plus);
        tap(&mut ui, minus);
        assert_eq!(
            ui.app.packages.installed[0].values[2],
            Setting::Number(1050.)
        );
        // Between the buttons nothing happens.
        tap(&mut ui, pos2(360., 330.));
        assert_eq!(
            ui.app.packages.installed[0].values[2],
            Setting::Number(1050.)
        );
        tap(&mut ui, crate::nav::BACK.center());
        assert_eq!(ui.app.navigation.page, Page::PackageSettings(0));
        // A time opens the stock wheels at its value. Confirming stores
        // the wheels' time, back leaves it.
        tap(&mut ui, setting(3).center());
        assert_eq!(ui.app.navigation.page, Page::PackageTime(0, 3));
        assert_eq!(ui.app.editors.datetime.night_minutes(), 7 * 60 + 30);
        assert_eq!(ui.app.package_time_title(), Some("Airing reminder"));
        ui.app.editors.datetime.begin_night(21 * 60 + 5);
        tap(&mut ui, crate::nav::BACK.center());
        assert_eq!(ui.app.navigation.page, Page::PackageSettings(0));
        assert_eq!(
            ui.app.packages.installed[0].values[3],
            Setting::Time(7 * 60 + 30)
        );
        tap(&mut ui, setting(3).center());
        ui.app.editors.datetime.begin_night(21 * 60 + 5);
        tap(&mut ui, pos2(660., 60.));
        assert_eq!(ui.app.navigation.page, Page::PackageSettings(0));
        assert_eq!(
            ui.app.packages.installed[0].values[3],
            Setting::Time(21 * 60 + 5)
        );
        // Text opens the keyboard with the current text. OK stores it.
        tap(&mut ui, setting(4).center());
        assert_eq!(ui.app.navigation.page, Page::PackageText(0, 4));
        assert!(ui.app.navigation.page.keyboard());
        assert_eq!(ui.app.editors.package_keyboard.text(), "Office");
        let mut keys = Vec::new();
        ui.app
            .editors
            .package_keyboard
            .layout(|key, rect| keys.push((key, rect.center())));
        let at = |wanted: KeyboardKey| keys.iter().find(|(key, _)| *key == wanted).unwrap().1;
        tap(&mut ui, at(KeyboardKey::Delete));
        tap(&mut ui, at(KeyboardKey::Space));
        tap(&mut ui, at(KeyboardKey::Char('q')));
        assert_eq!(ui.app.editors.package_keyboard.text(), "Offic q");
        tap(&mut ui, at(KeyboardKey::Submit));
        assert_eq!(ui.app.navigation.page, Page::PackageSettings(0));
        assert_eq!(
            ui.app.packages.installed[0].values[4],
            Setting::Text("Offic q".into())
        );
        // The limit counts characters: 24 for this setting.
        tap(&mut ui, setting(4).center());
        for _ in 0..30 {
            tap(&mut ui, at(KeyboardKey::Char('q')));
        }
        assert_eq!(ui.app.editors.package_keyboard.text().chars().count(), 24);
        tap(&mut ui, crate::nav::BACK.center());
        assert_eq!(ui.app.navigation.page, Page::PackageSettings(0));
        assert_eq!(
            ui.app.packages.installed[0].values[4],
            Setting::Text("Offic q".into())
        );
        tap(&mut ui, crate::nav::BACK.center());
        assert_eq!(ui.app.navigation.page, Page::Addons);
        tap(&mut ui, crate::nav::BACK.center());
        assert_eq!(ui.app.navigation.page, Page::Menu);
        assert_eq!(ui.app.navigation.scroll, scroll);
    }

    #[test]
    fn package_buttons_join_the_quick_panel_grid() {
        let mut ui = Preview::new().unwrap();
        ui.app.navigation.page = Page::Quick;
        assert_eq!(ui.app.quick_centers(), None);
        assert_eq!(ui.app.light_icon(), crate::nav::QUICK_LIGHT.icon.into());
        ui.egui
            .set_packages(&mut ui.app, Registry::load([rooms().dir]));
        let centers = ui.app.quick_centers().unwrap();
        // Five buttons: a row of three and a row of two.
        assert_eq!(centers.len(), 5);
        assert_eq!(centers[0].y, centers[2].y);
        assert_eq!(centers[4].y, centers[4].y);
        assert!(centers[4].y > centers[0].y);
        let mut pixels = vec![[0; 4]; SIDE * SIDE];
        let lit = |pixels: &[[u8; 4]], center: Pos2| {
            // Inside the circle, above the icon.
            let (x, y) = (center.x as usize - 20, center.y as usize - 33);
            pixels[y * SIDE + x][1] > 200
        };
        ui.render(&mut pixels).unwrap();
        assert!(!lit(&pixels, centers[4].into()));
        tap(&mut ui, centers[4]);
        assert_eq!(ui.app.navigation.page, Page::Quick);
        assert_eq!(
            ui.app.packages.installed[0].values[0],
            Setting::Toggle(true)
        );
        // The filled circle of a switch that is on, in a fresh frame.
        ui.render(&mut pixels).unwrap();
        assert!(lit(&pixels, centers[4].into()));
        // The shortcut opens the screen, and back returns to the panel.
        tap(&mut ui, centers[3]);
        assert_eq!(ui.app.navigation.page, Page::PackageScreen(0, 0));
        tap(&mut ui, crate::nav::BACK.center());
        assert_eq!(ui.app.navigation.page, Page::Quick);
        tap(&mut ui, centers[1]);
        assert_eq!(ui.app.navigation.page, Page::Light);
        ui.app.navigation.page = Page::Quick;
        tap(&mut ui, centers[2]);
        assert_eq!(ui.app.navigation.page, Page::Menu);
    }

    #[test]
    fn package_screens_follow_the_quick_panel_in_the_home_row() {
        let mut ui = Preview::new().unwrap();
        ui.egui
            .set_packages(&mut ui.app, Registry::load([rooms().dir]));
        assert_eq!(ui.app.packages.carousel_len(), 1);
        let mut ms: u64 = 1_000;
        let mut swipe = |ui: &mut Preview| {
            ms += 1_000;
            let at = |x: f32| pos2(x, 400.);
            let time = |extra| std::time::Duration::from_millis(ms + extra);
            ui.app.input_at(Pointer::Down(at(620.).into()), time(0));
            ui.app.input_at(Pointer::Move(at(80.).into()), time(100));
            ui.app.input_at(Pointer::Up(at(80.).into()), time(150));
            ui.app.tick_ui(time(2_000));
        };
        ui.app.navigation.page = Page::Sensors;
        swipe(&mut ui);
        assert_eq!(ui.app.navigation.page, Page::Quick);
        swipe(&mut ui);
        assert_eq!(ui.app.navigation.page, Page::Carousel(0));
        // The last page stays put without wrap-around.
        swipe(&mut ui);
        assert_eq!(ui.app.navigation.page, Page::Carousel(0));
        let mut pixels = vec![[0; 4]; SIDE * SIDE];
        ui.render(&mut pixels).unwrap();
        // The title of the screen is left to its own page: the room name
        // starts the body below the status bar.
        let lit = |pixels: &[[u8; 4]], x0: usize, y0: usize, x1: usize, y1: usize| {
            (y0..y1).any(|y| (x0..x1).any(|x| pixels[y * SIDE + x][1] > 200))
        };
        assert!(lit(&pixels, 30, 90, 200, 140));
        // Three dots, the last one current.
        let dot = |pixels: &[[u8; 4]], x: usize| pixels[36 * SIDE + x][1];
        assert!(dot(&pixels, 378) > dot(&pixels, 342));
        ui.app.screen.prefs.wrap = true;
        swipe(&mut ui);
        assert_eq!(ui.app.navigation.page, Page::Sensors);
        // Without the package the carousel page is gone.
        ui.app.navigation.page = Page::Carousel(0);
        ui.egui.set_packages(&mut ui.app, Registry::default());
        assert_eq!(ui.app.navigation.page, Page::Sensors);
    }

    #[test]
    fn the_home_screens_page_switches_screens_in_and_out_of_the_row() {
        let mut ui = Preview::new().unwrap();
        ui.egui
            .set_packages(&mut ui.app, Registry::load([rooms().dir]));
        ui.app.navigation.page = Page::Addons;
        let list = ui.app.addons_list(0.);
        assert_eq!(
            list.items[0].line,
            Line::Link {
                name: "Home screens",
                value: "1".into()
            }
        );
        tap(&mut ui, settings::row(0).center());
        assert_eq!(ui.app.navigation.page, Page::HomeScreens);
        let list = ui.app.home_screens_list(0.);
        assert_eq!(
            list.items[0].line,
            Line::Switch {
                name: "Climate",
                on: true,
                available: true
            }
        );
        let switch = settings::row(0).right_center() - vec2(60., 0.);
        tap(&mut ui, switch);
        assert_eq!(ui.app.packages.carousel_len(), 0);
        tap(&mut ui, switch);
        assert_eq!(ui.app.packages.carousel_len(), 1);
        tap(&mut ui, crate::nav::BACK.center());
        assert_eq!(ui.app.navigation.page, Page::Addons);
    }

    /// A copy of the rooms package in `root`.
    fn copy_rooms(root: &Path, name: &str) {
        let from = rooms().dir;
        for file in [
            "manifest.json",
            "settings.json",
            "screens/climate.json",
            "assets/rooms.svg",
            "assets/compact.svg",
        ] {
            let to = root.join(name).join(file);
            std::fs::create_dir_all(to.parent().unwrap()).unwrap();
            std::fs::copy(from.join(file), to).unwrap();
        }
    }

    #[test]
    fn installed_packages_reload_when_they_change() {
        let dir = std::env::temp_dir().join(format!("air-reload-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (root, store) = (dir.join("packages"), dir.join("values"));
        copy_rooms(&root, "home.rooms");
        // An installation in progress is hidden.
        copy_rooms(&root, ".incoming");
        let mut ui = Preview::new().unwrap();
        ui.egui.install_packages(&mut ui.app, &root, &store);
        assert_eq!(ui.app.packages.installed.len(), 1);
        assert!(ui.app.packages.failed.is_empty());
        ui.app.packages.toggle(0, 0);
        // Nothing happens until a change is reported.
        assert!(!ui.egui.reload_packages(&mut ui.app));
        ui.app.navigation.page = Page::PackageSettings(0);
        std::fs::remove_dir_all(root.join("home.rooms")).unwrap();
        ui.app.packages.reload = true;
        assert!(ui.egui.reload_packages(&mut ui.app));
        assert!(ui.app.packages.is_empty());
        assert_eq!(ui.app.navigation.page, Page::Menu);
        // Installed again, the package keeps its stored values.
        copy_rooms(&root, "home.rooms");
        ui.app.packages.reload = true;
        assert!(ui.egui.reload_packages(&mut ui.app));
        assert_eq!(
            ui.app.packages.installed[0].values[0],
            Setting::Toggle(true)
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn without_packages_the_free_cell_stays_empty() {
        let mut ui = Preview::new().unwrap();
        ui.app.navigation.page = Page::Menu;
        let (scroll, at) = menu_tap(Page::Addons).unwrap();
        ui.app.navigation.scroll = scroll;
        tap(&mut ui, at);
        assert_eq!(ui.app.navigation.page, Page::Menu);
    }

    #[test]
    fn a_failed_package_is_listed_but_does_not_open() {
        let mut ui = Preview::new().unwrap();
        let mut package = rooms();
        package.settings.items[2].label.en = "CO₂ alert".into();
        let problems = ui.egui.package_glyphs(&package);
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].code, "missing_glyph");
        assert_eq!(problems[0].path, "/items/2/label/en");
        assert_eq!(problems[0].message, "the panel cannot draw ₂");
        let mut registry = Registry::load([rooms().dir]);
        registry.fail(0, problems);
        ui.egui.set_packages(&mut ui.app, registry);
        ui.app.navigation.page = Page::Addons;
        let list = ui.app.addons_list(0.);
        assert_eq!(
            list.items[0].line,
            Line::Info {
                name: "rooms",
                value: "Not loaded".into(),
                dimmed: true
            }
        );
        tap(&mut ui, settings::row(0).center());
        assert_eq!(ui.app.navigation.page, Page::Addons);
    }

    #[test]
    fn the_installer_check_works_apart_from_the_panel() {
        let check = Preview::new().unwrap().egui.package_check();
        assert!(check(&rooms()).is_empty());
        let mut package = rooms();
        package.settings.items[2].label.en = "CO₂ alert".into();
        let problems = check(&package);
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].code, "missing_glyph");
    }

    #[test]
    fn checking_glyphs_leaves_painting_as_usual() {
        let render = |check: bool| {
            let mut ui = Preview::new().unwrap();
            if check {
                ui.egui.package_glyphs(&rooms());
            }
            ui.egui
                .set_packages(&mut ui.app, Registry::load([rooms().dir]));
            ui.app.navigation.page = Page::PackageSettings(0);
            let mut pixels = vec![[0; 4]; SIDE * SIDE];
            ui.render(&mut pixels).unwrap();
            pixels
        };
        assert!(render(true) == render(false));
    }
}
