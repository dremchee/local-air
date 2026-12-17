use super::*;
use crate::locale::Key;
use crate::nav::{MENU_HEIGHT, MENU_TOP, ROWS, ROW_HEIGHT};
pub(super) const MENU: [(Key, &str); 18] = [
    (Key::QingpingPlus, "qingpingApp"),
    (Key::QingpingIot, "qingpingIoTApp"),
    (Key::Automation, "automation"),
    (Key::SystemUpdate, "upgrade"),
    (Key::Screen, "screen"),
    (Key::ResetSensors, "calibration"),
    (Key::Offsets, "offset"),
    (Key::Standard, "standard"),
    (Key::Units, "unit"),
    (Key::BatteryPercent, "battery"),
    (Key::DateTime, "datetime"),
    (Key::Location, "location"),
    (Key::Pm25Sensor, "sensor"),
    (Key::Language, "language"),
    (Key::ResetSettings, "reset"),
    (Key::About, "about"),
    (Key::PrivateCloud, "private"),
    (Key::WebAccess, "web"),
];
const _: () = assert!(MENU.len().div_ceil(2) == ROWS);

const LABEL_WIDTH: f32 = 222.;

const LABEL_FONT: f32 = 30.;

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
        self.image(p, "back", 30., 30.);
        p.text(
            pos2(130., 60.),
            Align2::LEFT_CENTER,
            self.nav.screen.prefs.locale.text(Key::Settings),
            FontId::proportional(30.),
            Color32::WHITE,
        );
    }

    pub(super) fn menu(&self, p: &Painter) {
        let alpha = self.nav.motion.bar_opacity();
        if alpha > 0. {
            let ratio = MENU_HEIGHT / (MENU_HEIGHT + crate::nav::MAX_SCROLL);
            p.rect_filled(
                Rect::from_min_size(
                    pos2(712., MENU_TOP + self.nav.scroll * ratio),
                    vec2(8., MENU_HEIGHT * ratio),
                ),
                4.,
                Color32::from_white_alpha((76. * alpha) as u8),
            );
        }
    }
    pub(super) fn menu_grid(&self, p: &Painter) {
        for (index, (title, key)) in MENU.into_iter().enumerate() {
            let x = 18. + (index % 2) as f32 * 351.;
            let y = (index / 2) as f32 * ROW_HEIGHT;
            let tile = Rect::from_min_size(pos2(x, y), vec2(333., 100.));

            p.rect_filled(tile, 24., Color32::from_rgb(39, 41, 59));
            if key == "web" {
                let center = pos2(x + 55., y + 50.);
                let stroke = egui::Stroke::new(3_f32, Color32::WHITE);
                p.circle_stroke(center, 23., stroke);
                p.add(egui::Shape::ellipse_stroke(center, vec2(11., 23.), stroke));
                for dy in [-8., 8.] {
                    p.line_segment([center + vec2(-21., dy), center + vec2(21., dy)], stroke);
                }
            } else {
                self.image(p, key, x + 27., y + 22.);
            }
            let title = self.nav.screen.prefs.locale.text(title);
            let label = p.layout_no_wrap(
                tile_label(p, title),
                FontId::proportional(LABEL_FONT),
                Color32::WHITE,
            );
            p.galley(
                pos2(x + 98., y + 50. - label.size().y / 2.),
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
        assert_eq!(n.page, Page::DateTime(datetime::View::Main));
    }

    #[test]
    fn all_visible_tiles_open_the_named_page_and_return_to_the_same_position() {
        let cases = [
            (Key::QingpingPlus, Page::Plus),
            (Key::QingpingIot, Page::Iot),
            (Key::Automation, Page::Automation),
            (Key::SystemUpdate, Page::Update),
            (Key::Screen, Page::Screen),
            (Key::ResetSensors, Page::Offset(offset::View::Reset)),
            (Key::Offsets, Page::Offset(offset::View::Main)),
            (Key::Standard, Page::Units(units::View::Standard)),
            (Key::Units, Page::Units(units::View::Main)),
            (Key::BatteryPercent, Page::Battery),
            (Key::DateTime, Page::DateTime(datetime::View::Main)),
            (Key::Location, Page::Location(location::View::Main)),
            (Key::Pm25Sensor, Page::Pm25),
            (Key::Language, Page::Language),
            (Key::ResetSettings, Page::Reset(reset::View::Main)),
            (Key::About, Page::About),
            (Key::PrivateCloud, Page::PrivateCloud),
            (Key::WebAccess, Page::Web),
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
            tap(&mut n, 60., 60.);
            assert_eq!((n.page, n.scroll), (Page::Menu, scroll), "{page:?}");
            assert_eq!(n.screen.prefs, prefs);
            assert!(!n.reset_pending);
        }
        tap(&mut n, 60., 60.);
        assert_eq!(n.page, Page::Quick);
    }
}
