use super::*;
use crate::geometry::point;

const MS: fn(u64) -> Duration = Duration::from_millis;

/// A field as a frame leaves it: 20 pixels a character from x = 200.
fn field(text: &str) -> Field {
    let mut field = Field::default();
    for c in text.chars() {
        assert!(field.insert(c, 64));
    }
    measured(field)
}

fn measured(mut field: Field) -> Field {
    let ends = field.text().char_indices().map(|(i, _)| i);
    let ends: Vec<_> = ends.chain([field.text().len()]).collect();
    let stops = ends.into_iter().enumerate();
    *field.stops.get_mut() = stops.map(|(n, i)| (i, 200. + 20. * n as f32)).collect();
    field
}

fn tap(field: &mut Field, x: f32, now: u64, masked: bool) {
    field.press(point(x, 166.));
    assert!(field.release(point(x, 166.), MS(now), masked));
}

fn selected(field: &Field) -> &str {
    &field.text()[field.selection()]
}

#[test]
fn taps_place_the_caret_then_select_the_word_and_all() {
    let mut f = field("дом 5, new");
    tap(&mut f, 221., 1000, false);
    assert_eq!((f.caret(), selected(&f)), (2, ""));
    tap(&mut f, 221., 1200, false);
    assert_eq!(selected(&f), "дом");
    tap(&mut f, 221., 1400, false);
    assert_eq!(selected(&f), "дом 5, new");
    tap(&mut f, 221., 1600, false);
    assert_eq!((f.caret(), selected(&f)), (2, ""));
    // Late or far taps start over.
    tap(&mut f, 221., 2100, false);
    tap(&mut f, 360., 2200, false);
    assert_eq!((f.caret(), selected(&f)), (11, ""));
    tap(&mut f, 281., 3000, false);
    tap(&mut f, 281., 3100, false);
    assert_eq!(selected(&f), "5");
    // Between two separators there is no word, only the separators.
    tap(&mut f, 320., 4000, false);
    tap(&mut f, 320., 4100, false);
    assert_eq!(selected(&f), ", ");
}

#[test]
fn a_double_tap_on_masked_text_selects_all_of_it() {
    let mut f = field("my pass word");
    tap(&mut f, 221., 1000, true);
    tap(&mut f, 221., 1100, true);
    assert_eq!(selected(&f), "my pass word");
}

#[test]
fn a_drag_selects_both_ways_and_typing_replaces_it() {
    let mut f = field("aё北b");
    f.press(point(260., 166.));
    assert!(!f.drag(point(255., 166.)));
    assert!(f.drag(point(221., 400.)));
    assert_eq!((f.caret(), selected(&f)), (1, "ё北"));
    assert!(f.release(point(221., 400.), MS(0), false));
    assert!(f.insert('Ю', 7));
    assert_eq!((f.text(), f.caret()), ("aЮb", 3));

    let mut f = measured(f);
    f.press(point(200., 166.));
    f.drag(point(700., 166.));
    assert_eq!(selected(&f), "aЮb");
    f.delete();
    assert_eq!((f.text(), f.caret()), ("", 0));
}

#[test]
fn a_full_field_keeps_its_selection_when_the_letter_does_not_fit() {
    let mut f = field("abcd");
    f.press(point(200., 166.));
    f.drag(point(220., 166.));
    assert_eq!(selected(&f), "a");
    assert!(!f.insert('北', 4));
    assert_eq!((f.text(), selected(&f)), ("abcd", "a"));
    assert!(f.insert('x', 4));
    assert_eq!(f.text(), "xbcd");
    assert!(!f.insert('y', 4));
}

#[test]
fn a_cancelled_touch_stops_selecting() {
    let mut f = field("abcd");
    f.press(point(200., 166.));
    f.drag(point(240., 166.));
    f.cancel();
    assert_eq!((f.text(), selected(&f)), ("abcd", "ab"));
    // The finger still on the glass no longer selects.
    assert!(!f.drag(point(280., 166.)));
    // A touch outside the field is not for it.
    f.press(point(360., 300.));
    assert!(!f.release(point(360., 300.), MS(5), false));
}

#[test]
fn a_limit_in_characters_counts_the_selection_as_free_room() {
    let mut f = field("ёё");
    assert!(!f.insert('я', Limit::Chars(2)));
    f.press(point(200., 166.));
    f.drag(point(240., 166.));
    assert!(f.insert('北', Limit::Chars(2)));
    assert!(f.insert('b', Limit::Chars(2)));
    assert!(!f.insert('c', Limit::Chars(2)));
    assert_eq!(f.text(), "北b");
}

#[test]
fn quick_taps_on_the_edge_of_a_long_value_step_along_it() {
    let mut f = field("abcdefgh");
    tap(&mut f, 200., 1000, false);
    f.offset.set(40.);
    tap(&mut f, 200., 1100, false);
    assert_eq!((f.caret(), selected(&f)), (0, ""));
    tap(&mut f, 200., 1200, false);
    assert_eq!(selected(&f), "abcdefgh");
}
