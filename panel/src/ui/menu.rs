use super::*;
use crate::app::grid::MENU_GRID;
use crate::locale::Key;
use crate::nav::{MENU_TOP, ROWS};
use air_ui::container::Grid;
pub(super) const MENU: [(Key, &str); 15] = [
    (Key::Screen, "screen"),
    (Key::Navigation, "navigation"),
    (Key::Language, "language"),
    (Key::DateTime, "datetime"),
    (Key::Location, "location"),
    (Key::Units, "unit"),
    (Key::Standard, "standard"),
    (Key::Pm25Sensor, "sensor"),
    (Key::Offsets, "offset"),
    (Key::ResetSensors, "calibration"),
    (Key::WebAccess, "web"),
    (Key::PrivateCloud, "private"),
    (Key::SystemUpdate, "upgrade"),
    (Key::ResetSettings, "reset"),
    (Key::About, "about"),
];
const _: () = assert!(MENU.len().div_ceil(2) == ROWS);

#[cfg(test)]
use air_ui::widget::tile::{label as tile_label, label_width, LABEL_WIDTH};
use air_ui::widget::MenuTile;

impl Egui {
    pub(super) fn menu_header(&self, app: &App, p: &Painter) {
        self.page_header(p, app.screen.prefs.locale.text(Key::Settings));
    }

    pub(super) fn menu(&self, app: &App, p: &Painter) {
        if self.gpu_active() {
            let scroll = app.visual_scroll();
            self.menu_grid_at(app, p, MENU_TOP - scroll);
            self.fade_under_header(p, MENU_TOP, scroll);
            self.menu_header(app, p);
        }
        self.scroll_indicator(app, p, SIDE as f32);
    }
    pub(super) fn menu_grid(&self, app: &App, p: &Painter) {
        self.menu_grid_at(app, p, 0.);
    }

    fn menu_grid_at(&self, app: &App, p: &Painter, offset: f32) {
        for (index, (title, key)) in MENU.into_iter().enumerate() {
            let tile = Grid {
                origin: crate::input::geometry::point(MENU_GRID.origin.x, offset),
                ..MENU_GRID
            }
            .cell(index);
            if self.gpu_active() && !p.clip_rect().intersects(tile.into()) {
                continue;
            }

            MenuTile {
                title: app.screen.prefs.locale.text(title),
                icon: self.icon(key),
            }
            .paint(p, tile.into());
        }
        if app.addons.listed().next().is_some() {
            let tile = Grid {
                origin: crate::input::geometry::point(MENU_GRID.origin.x, offset),
                ..MENU_GRID
            }
            .cell(MENU.len());
            MenuTile {
                title: app.screen.prefs.locale.text(Key::AddOns),
                icon: self.icon("sensor"),
            }
            .paint(p, tile.into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{datetime, location, offset, reset, touch::Pointer, units};

    #[test]
    fn tile_labels_wrap_on_two_lines_and_end_with_an_ellipsis() {
        let ui = Preview::new().unwrap();
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(SIDE as f32, SIDE as f32));
        let _ = ui.egui.ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            },
            |egui_ui| {
                let p = egui_ui.painter();
                let check = |title: &str| {
                    let label = tile_label(p, title);
                    let lines: Vec<&str> = label.lines().collect();
                    assert!((1..=2).contains(&lines.len()), "{label}");
                    for line in &lines {
                        assert!(label_width(p, line) <= LABEL_WIDTH, "{line}");
                    }
                    if !label.contains('…') {
                        assert_eq!(
                            lines.join(" "),
                            title.split_whitespace().collect::<Vec<_>>().join(" ")
                        );
                    }
                    label
                };
                for locale in crate::locale::Locale::ALL {
                    if locale.chinese() && !ui.app.editors.cjk {
                        continue;
                    }
                    for (title, _) in MENU {
                        check(locale.text(title));
                    }
                }
                assert_eq!(check("Поправка показаний"), "Поправка\nпоказаний");
                assert!(check("Местоположение").ends_with('…'));
                assert!(check("Местоположение").starts_with("Местоположе"));
                let long = check("один два три четыре пять шесть семь восемь");
                assert_eq!(long.lines().count(), 2);
                assert!(long.ends_with('…'));
            },
        );
    }

    #[test]
    fn grid_slides_under_the_title_and_reaches_the_last_pixel() {
        let mut ui = Preview::new().unwrap();
        ui.app.navigation.page = Page::Menu;
        let mut pixels = vec![[0; 4]; SIDE * SIDE];
        ui.render(&mut pixels).unwrap();
        let initial = pixels.clone();
        let bg = initial[0];
        let tile = initial[170 * SIDE + 335];
        assert_ne!(tile, bg);

        // At this offset the first row starts above the old clip at 120,
        // and the sixth row is visible through the bottom of the screen.
        ui.app.navigation.scroll = 38.;
        ui.render(&mut pixels).unwrap();
        let red = |y: usize| pixels[y * SIDE + 300][2];
        assert!(bg[2] < red(100) && red(100) < red(120));
        assert!(red(120) < red(140) && red(140) < tile[2]);
        assert_eq!(pixels[(SIDE - 1) * SIDE + 35], tile);
        let still = pixels.clone();
        ui.render(&mut pixels).unwrap();
        assert!(pixels == still);

        ui.app.navigation.scroll = nav::MAX_SCROLL;
        ui.render(&mut pixels).unwrap();
        let end = SIDE - settings::GAP as usize;
        assert_eq!(pixels[(end - 1) * SIDE + 300], tile);
        assert!(pixels[end * SIDE..].iter().all(|&pixel| pixel == bg));
        ui.app.navigation.scroll = 0.;
        ui.render(&mut pixels).unwrap();
        assert!(pixels == initial);
    }

    #[test]
    fn only_a_visible_tile_accepts_taps_in_the_last_twenty_pixels() {
        let mut n = App::co2();
        n.navigation.page = Page::Menu;
        let tap = |n: &mut App| {
            n.input(Pointer::button(150., 710., true));
            n.input(Pointer::button(150., 710., false));
        };
        n.navigation.scroll = nav::MAX_SCROLL;
        tap(&mut n);
        assert_eq!(n.navigation.page, Page::Menu);
        n.navigation.scroll = 38.;
        tap(&mut n);
        assert_eq!(n.navigation.page, Page::Web);
    }

    #[test]
    fn all_visible_tiles_open_the_named_page_and_return_to_the_same_position() {
        let cases = [
            (Key::Screen, Page::Screen),
            (Key::Navigation, Page::Navigation),
            (Key::Language, Page::Language),
            (Key::DateTime, Page::DateTime(datetime::View::Main)),
            (Key::Location, Page::Location(location::View::Main)),
            (Key::Units, Page::Units(units::View::Main)),
            (Key::Standard, Page::Units(units::View::Standard)),
            (Key::Pm25Sensor, Page::Pm25),
            (Key::Offsets, Page::Offset(offset::View::Main)),
            (Key::ResetSensors, Page::Offset(offset::View::Reset)),
            (Key::WebAccess, Page::Web),
            (Key::PrivateCloud, Page::PrivateCloud),
            (Key::SystemUpdate, Page::Update),
            (Key::ResetSettings, Page::Reset(reset::View::Main)),
            (Key::About, Page::About),
        ];
        assert_eq!(MENU.len(), cases.len());
        let mut n = App::co2();
        let prefs = n.screen.prefs;
        let tap = |n: &mut App, x, y| {
            n.input(Pointer::button(x, y, true));
            n.input(Pointer::button(x, y, false));
        };
        n.navigation.page = Page::Quick;
        tap(&mut n, 550., 345.);
        for (index, ((key, _), (title, page))) in MENU.iter().zip(cases).enumerate() {
            assert_eq!(*key, title);
            let top = crate::nav::ROW_HEIGHT * (index / 2) as f32;
            let scroll = top.min(crate::nav::MAX_SCROLL);
            n.navigation.scroll = scroll;
            tap(
                &mut n,
                180. + (index % 2) as f32 * 351.,
                MENU_TOP + top - scroll + 50.,
            );
            assert_eq!(n.navigation.page, page);
            // The reset dialog has no back arrow, only Cancel.
            if matches!(page, Page::Reset(_)) {
                tap(&mut n, 195., 660.);
            } else {
                tap(&mut n, 60., 60.);
            }
            assert_eq!(
                (n.navigation.page, n.navigation.scroll),
                (Page::Menu, scroll),
                "{page:?}"
            );
            assert_eq!(n.screen.prefs, prefs);
            assert!(!n.maintenance.reset_pending);
        }
        tap(&mut n, 60., 60.);
        assert_eq!(n.navigation.page, Page::Quick);
    }
}
