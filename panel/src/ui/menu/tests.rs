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
fn add_ons_share_the_last_row_with_about_only_when_listed() {
    let mut ui = Preview::new().unwrap();
    ui.app.navigation.page = Page::Menu;
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    assert_eq!(ui.app.menu_limit(), nav::MAX_SCROLL);
    ui.render(&mut frame).unwrap();
    ui.app.navigation.scroll = nav::MAX_SCROLL;
    ui.render(&mut frame).unwrap();
    assert_eq!(frame[650 * SIDE + 530], frame[650 * SIDE]);
    ui.app.addons.entry("test").manifest = Some(air_addon::wire::Manifest {
        name: "Test".into(),
        screens: vec!["One".into()],
        ..Default::default()
    });
    let limit = ui.app.menu_limit();
    assert_eq!(limit, nav::MAX_SCROLL);
    ui.app.navigation.scroll = limit;
    ui.render(&mut frame).unwrap();
    assert_ne!(frame[650 * SIDE + 530], frame[650 * SIDE]);
    for down in [true, false] {
        ui.app.input(Pointer::button(530., 650., down));
    }
    assert_eq!(ui.app.navigation.page, Page::Addons);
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
    assert_eq!(n.navigation.page, Page::Update);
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
        (Key::Sensors, Page::Offset(offset::View::Sensors)),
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
