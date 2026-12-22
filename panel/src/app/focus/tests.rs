use super::*;
use crate::mqtt_settings::{Field, View};
use air_ui::geometry::point;

const PAGES: [Page; 4] = [
    Page::Wifi(wifi::View::Name),
    Page::Wifi(wifi::View::Password),
    Page::Location(location::View::Search),
    Page::Broker(View::Input(Field::Username)),
];

fn touch(ui: &mut crate::Preview, event: Pointer, now: u64) -> bool {
    ui.app.input_at(event, Duration::from_millis(now))
}

/// A frame gives the field the places of its characters.
fn frame(ui: &mut crate::Preview) {
    let mut pixels = vec![[0; 4]; crate::SIDE * crate::SIDE];
    ui.render(&mut pixels).unwrap();
}

fn key(ui: &crate::Preview, wanted: KeyboardKey) -> Point {
    let mut center = None;
    let keyboard = ui.app.focused(ui.app.focus().unwrap());
    keyboard.layout(|key, area| {
        if key == wanted {
            center = Some(area.center());
        }
    });
    center.unwrap()
}

#[test]
fn every_field_selects_with_a_drag_and_types_over_the_selection() {
    let mut ui = crate::Preview::new().unwrap();
    for page in PAGES {
        ui.app.navigation.page = page;
        let focus = ui.app.focus().unwrap();
        ui.app.focused_mut(focus).preset("abcd", 64);
        frame(&mut ui);
        let place = |ui: &crate::Preview, index| {
            let field = &ui.app.focused(focus).field;
            point(field.place_of(index).unwrap(), 166.)
        };
        let (from, to) = (place(&ui, 1), place(&ui, 3));
        touch(&mut ui, Pointer::Down(from), 1000);
        assert!(ui.app.touching(), "{page:?}");
        touch(&mut ui, Pointer::Move(to), 1050);
        assert_eq!(ui.app.focused(focus).field.selection(), 1..3, "{page:?}");
        // The finger may leave over the keys without pressing one.
        touch(&mut ui, Pointer::Up(point(to.x, 400.)), 1100);
        assert!(!ui.app.touching());
        assert_eq!(ui.app.focused(focus).text(), "abcd");
        let q = key(&ui, KeyboardKey::Char('q'));
        touch(&mut ui, Pointer::Down(q), 2000);
        touch(&mut ui, Pointer::Up(q), 2050);
        assert_eq!(ui.app.focused(focus).text(), "aqd", "{page:?}");
        assert_eq!(ui.app.navigation.page, page);
    }
}

#[test]
fn only_a_page_with_a_field_has_the_focus() {
    let mut ui = crate::Preview::new().unwrap();
    for page in PAGES {
        ui.app.navigation.page = page;
        assert!(ui.app.focus().is_some() && page.keyboard());
        assert!(ui.app.next_caret_blink().is_some());
    }
    for page in [
        Page::Menu,
        Page::Wifi(wifi::View::List),
        Page::Broker(View::Main),
        Page::Offset(crate::offset::View::Keyboard),
        Page::PackageText(9, 0),
    ] {
        ui.app.navigation.page = page;
        assert!(ui.app.focus().is_none(), "{page:?}");
    }
}

#[test]
fn a_cancelled_touch_hides_the_password_and_lets_go_of_the_field() {
    let mut ui = crate::Preview::new().unwrap();
    ui.app.navigation.page = PAGES[1];
    let focus = ui.app.focus().unwrap();
    let eye = point(615., 170.);
    touch(&mut ui, Pointer::Down(eye), 10);
    touch(&mut ui, Pointer::Up(eye), 20);
    assert!(ui.app.focused(focus).reveal);
    touch(&mut ui, Pointer::Down(point(360., 166.)), 30);
    touch(&mut ui, Pointer::Cancel, 40);
    assert!(!ui.app.focused(focus).reveal && !ui.app.touching());
    // A finger that leaves the eye changes nothing.
    touch(&mut ui, Pointer::Down(eye), 50);
    touch(&mut ui, Pointer::Up(point(615., 400.)), 60);
    assert!(!ui.app.focused(focus).reveal);
}

#[test]
fn a_double_tap_selects_a_word_but_a_whole_password() {
    let mut ui = crate::Preview::new().unwrap();
    for (page, selected) in [(PAGES[0], 5..12), (PAGES[1], 0..14)] {
        ui.app.navigation.page = page;
        let focus = ui.app.focus().unwrap();
        ui.app.focused_mut(focus).preset("Home network 5", 64);
        frame(&mut ui);
        let x = ui.app.focused(focus).field.place_of(8).unwrap();
        for (now, selection) in [(1000, 8..8), (1200, selected)] {
            touch(&mut ui, Pointer::Down(point(x, 166.)), now);
            touch(&mut ui, Pointer::Up(point(x, 166.)), now + 50);
            assert_eq!(ui.app.focused(focus).field.selection(), selection);
        }
    }
}
