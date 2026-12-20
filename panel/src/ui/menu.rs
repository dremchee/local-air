use super::*;
use crate::locale::Key;
use crate::nav::{MENU_TOP, ROWS, ROW_HEIGHT};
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

const ICON_X: f32 = 27.;
const ICON_SIZE: f32 = 40.;
const LABEL_X: f32 = ICON_X + ICON_SIZE + 19.;
const LABEL_WIDTH: f32 = 222.;

const LABEL_FONT: f32 = text::LABEL;

fn label_width(p: &Painter, text: &str) -> f32 {
    p.layout_no_wrap(
        text.to_owned(),
        FontId::proportional(LABEL_FONT),
        Color32::WHITE,
    )
    .size()
    .x
}

/// Shorten a line that is too wide and end it with an ellipsis.
fn ellipsize(p: &Painter, line: &str) -> String {
    let mut chars: Vec<char> = line.chars().collect();
    loop {
        let text: String = chars.iter().collect::<String>().trim_end().to_owned() + "…";
        if chars.is_empty() || label_width(p, &text) <= LABEL_WIDTH {
            return text;
        }
        chars.pop();
    }
}

/// Every tile label uses one size. Words wrap onto at most two lines, and a
/// line that still does not fit ends with an ellipsis.
fn tile_label(p: &Painter, title: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    for word in title.split_whitespace() {
        match lines.last_mut() {
            Some(line) if label_width(p, &format!("{line} {word}")) <= LABEL_WIDTH => {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(word.to_owned()),
        }
    }
    let more = lines.len() > 2;
    lines.truncate(2);
    let last = lines.len().saturating_sub(1);
    for (index, line) in lines.iter_mut().enumerate() {
        if (more && index == last) || label_width(p, line) > LABEL_WIDTH {
            *line = ellipsize(p, line);
        }
    }
    lines.join("\n")
}

impl Egui {
    pub(super) fn menu_header(&self, p: &Painter) {
        self.page_header(p, self.nav.screen.prefs.locale.text(Key::Settings));
    }

    pub(super) fn menu(&self, p: &Painter) {
        if self.gpu_active() {
            let scroll = self.nav.visual_scroll();
            self.menu_grid_at(p, MENU_TOP - scroll);
            self.fade_under_header(p, MENU_TOP, scroll);
            self.menu_header(p);
        }
        self.scroll_indicator(p, SIDE as f32);
    }
    pub(super) fn menu_grid(&self, p: &Painter) {
        self.menu_grid_at(p, 0.);
    }

    fn menu_grid_at(&self, p: &Painter, offset: f32) {
        for (index, (title, key)) in MENU.into_iter().enumerate() {
            let x = layout::TILE_GAP + (index % 2) as f32 * (layout::TILE_WIDTH + layout::TILE_GAP);
            let y = offset + (index / 2) as f32 * ROW_HEIGHT;
            let tile =
                Rect::from_min_size(pos2(x, y), vec2(layout::TILE_WIDTH, layout::TILE_HEIGHT));
            if self.gpu_active() && !p.clip_rect().intersects(tile) {
                continue;
            }

            p.rect_filled(tile, 24., settings::SURFACE);
            p.image(
                self.icons[key].id(),
                Rect::from_min_size(
                    pos2(x + ICON_X, tile.center().y - ICON_SIZE / 2.),
                    vec2(ICON_SIZE, ICON_SIZE),
                ),
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                Color32::WHITE,
            );
            let title = self.nav.screen.prefs.locale.text(title);
            let label = p.layout_no_wrap(
                tile_label(p, title),
                FontId::proportional(LABEL_FONT),
                Color32::WHITE,
            );
            p.galley(
                pos2(x + LABEL_X, tile.center().y - label.size().y / 2.),
                label,
                Color32::WHITE,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{datetime, location, offset, reset, touch::Pointer, units};

    #[test]
    fn tile_labels_wrap_on_two_lines_and_end_with_an_ellipsis() {
        let ui = Egui::new().unwrap();
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(SIDE as f32, SIDE as f32));
        let _ = ui.ctx.run_ui(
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
                    if locale.chinese() && !ui.nav.cjk {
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
        let mut ui = Egui::new().unwrap();
        ui.nav.page = Page::Menu;
        let mut pixels = vec![[0; 4]; SIDE * SIDE];
        ui.render(&mut pixels).unwrap();
        let initial = pixels.clone();
        let bg = initial[0];
        let tile = initial[170 * SIDE + 335];
        assert_ne!(tile, bg);

        // At this offset the first row starts above the old clip at 120,
        // and the sixth row is visible through the bottom of the screen.
        ui.nav.scroll = 38.;
        ui.render(&mut pixels).unwrap();
        let red = |y: usize| pixels[y * SIDE + 300][2];
        assert!(bg[2] < red(100) && red(100) < red(120));
        assert!(red(120) < red(140) && red(140) < tile[2]);
        assert_eq!(pixels[(SIDE - 1) * SIDE + 35], tile);
        let still = pixels.clone();
        ui.render(&mut pixels).unwrap();
        assert!(pixels == still);

        ui.nav.scroll = nav::MAX_SCROLL;
        ui.render(&mut pixels).unwrap();
        let end = SIDE - settings::GAP as usize;
        assert_eq!(pixels[(end - 1) * SIDE + 300], tile);
        assert!(pixels[end * SIDE..].iter().all(|&pixel| pixel == bg));
        ui.nav.scroll = 0.;
        ui.render(&mut pixels).unwrap();
        assert!(pixels == initial);
    }

    #[test]
    fn only_a_visible_tile_accepts_taps_in_the_last_twenty_pixels() {
        let mut n = Navigation::co2();
        n.page = Page::Menu;
        let tap = |n: &mut Navigation| {
            n.input(Pointer::button(150., 710., true));
            n.input(Pointer::button(150., 710., false));
        };
        n.scroll = nav::MAX_SCROLL;
        tap(&mut n);
        assert_eq!(n.page, Page::Menu);
        n.scroll = 38.;
        tap(&mut n);
        assert_eq!(n.page, Page::Web);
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
        let mut n = Navigation::co2();
        let prefs = n.screen.prefs;
        let tap = |n: &mut Navigation, x, y| {
            n.input(Pointer::button(x, y, true));
            n.input(Pointer::button(x, y, false));
        };
        n.page = Page::Quick;
        tap(&mut n, 550., 345.);
        for (index, ((key, _), (title, page))) in MENU.iter().zip(cases).enumerate() {
            assert_eq!(*key, title);
            let top = ROW_HEIGHT * (index / 2) as f32;
            let scroll = top.min(crate::nav::MAX_SCROLL);
            n.scroll = scroll;
            tap(
                &mut n,
                180. + (index % 2) as f32 * 351.,
                MENU_TOP + top - scroll + 50.,
            );
            assert_eq!(n.page, page);
            // The reset dialog has no back arrow, only Cancel.
            if matches!(page, Page::Reset(_)) {
                tap(&mut n, 195., 660.);
            } else {
                tap(&mut n, 60., 60.);
            }
            assert_eq!((n.page, n.scroll), (Page::Menu, scroll), "{page:?}");
            assert_eq!(n.screen.prefs, prefs);
            assert!(!n.reset_pending);
        }
        tap(&mut n, 60., 60.);
        assert_eq!(n.page, Page::Quick);
    }
}
