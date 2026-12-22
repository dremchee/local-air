use super::*;
use crate::{container::Grid, widget::list::Item};

const MS: fn(u64) -> Duration = Duration::from_millis;

fn list(keys: &[&'static str]) -> List<'static, ()> {
    let items = keys.iter().map(|key| {
        let line = Line::Plain {
            name: key,
            value: String::new(),
        };
        Item::still(line).key(key)
    });
    List::new(
        Grid::new((30., 120.), 1, (660., 80.), (0., 20.)),
        items.collect(),
    )
}

#[test]
fn rows_slide_fade_in_and_come_to_rest() {
    let (short, long) = (list(&["auto", "zone"]), list(&["auto", "date", "zone"]));
    let mut rows = Rows::default();
    rows.change(&short, &long, MS(100));
    // Nothing jumps on the frame of the change.
    assert_eq!(rows.place(Some("zone"), MS(100)), (-100., 1.));
    assert_eq!(rows.place(Some("date"), MS(100)), (0., 0.));
    assert_eq!(rows.place(Some("auto"), MS(100)), (0., 1.));
    let (shift, _) = rows.place(Some("zone"), MS(156));
    assert!((-52. ..-48.).contains(&shift));
    assert!(rows.moving(MS(156)));
    assert!(!rows.moving(MS(400)));
    assert_eq!(rows.place(Some("zone"), MS(400)), (0., 1.));
}

#[test]
fn a_change_undone_halfway_continues_from_the_same_places() {
    let (short, long) = (list(&["auto", "zone"]), list(&["auto", "date", "zone"]));
    let faded = |rows: &Rows, ms| rows.left(MS(ms)).next().unwrap().2;
    let mut rows = Rows::default();
    rows.change(&short, &long, MS(0));
    let shown = 220. + 100. + rows.place(Some("zone"), MS(90)).0;
    let alpha = rows.place(Some("date"), MS(90)).1;
    assert!(alpha > 0.4);
    rows.change(&long, &short, MS(90));
    assert_eq!(220. + rows.place(Some("zone"), MS(90)).0, shown);
    assert!((faded(&rows, 90) - alpha).abs() < 1e-5);
    // And once more, while the row is still fading out.
    let alpha = faded(&rows, 110);
    let shown = 220. + rows.place(Some("zone"), MS(110)).0;
    rows.change(&short, &long, MS(110));
    assert_eq!(320. + rows.place(Some("zone"), MS(110)).0, shown);
    assert!((rows.place(Some("date"), MS(110)).1 - alpha).abs() < 1e-5);
    assert_eq!(rows.rows.iter().filter(|r| r.key == "date").count(), 1);
    assert_eq!(rows.left(MS(110)).count(), 0);
    assert!(!rows.moving(MS(500)));
}

#[test]
fn a_new_row_shows_only_after_the_old_one_is_gone() {
    let mut rows = Rows::default();
    rows.change(&list(&["notice"]), &list(&["date"]), MS(0));
    for ms in 0..400 {
        let new = rows.place(Some("date"), MS(ms)).1;
        let old = rows.left(MS(ms)).next().unwrap().2;
        assert!(new == 0. || old == 0., "{ms}: {new} {old}");
    }
}

#[test]
fn rows_without_a_key_and_equal_lists_do_not_move() {
    let mut plain = list(&["a", "b"]);
    for item in &mut plain.items {
        item.key = None;
    }
    let mut rows = Rows::default();
    rows.change(&plain, &list(&[]), MS(0));
    rows.change(&list(&["a", "b"]), &list(&["a", "b"]), MS(0));
    assert!(!rows.moving(MS(0)));
}

#[test]
fn rows_slide_out_from_under_another_row_and_back() {
    let short = list(&["auto", "zone"]);
    let mut long = list(&["auto", "zone", "date", "time"]);
    for item in &mut long.items[2..] {
        item.under = Some("zone");
    }
    let mut rows = Rows::default();
    rows.change(&short, &long, MS(0));
    // Both start in the place of the row above and stay opaque.
    assert_eq!(rows.place(Some("date"), MS(0)), (-100., 1.));
    assert_eq!(rows.place(Some("time"), MS(0)), (-200., 1.));
    assert_eq!(rows.place(Some("zone"), MS(0)), (0., 1.));
    // Turned back halfway, they return from where they are.
    let shown = 420. + rows.place(Some("time"), MS(60)).0;
    rows.change(&long, &short, MS(60));
    let at = |rows: &Rows, ms| {
        let time = rows
            .left(MS(ms))
            .find(|(left, ..)| left.place.min.y == 420.);
        time.map(|(left, area, alpha)| (left.edge, area.min.y, alpha))
    };
    assert_eq!(at(&rows, 60), Some((Some(300.), shown, 1.)));
    assert_eq!(at(&rows, 600), Some((Some(300.), 220., 1.)));
    assert!(!rows.moving(MS(600)));
    // And out again before they are gone.
    let shown = at(&rows, 90).unwrap().1;
    rows.change(&short, &long, MS(90));
    assert_eq!(420. + rows.place(Some("time"), MS(90)).0, shown);
    assert_eq!(rows.left(MS(90)).count(), 0);
    assert_eq!(rows.place(Some("time"), MS(600)), (0., 1.));
}
