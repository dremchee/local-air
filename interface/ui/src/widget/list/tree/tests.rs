use super::*;
use crate::{geometry::point, widget::list::Rows};
use std::time::Duration;

fn link(name: &'static str) -> Node<'static, &'static str> {
    let line = Line::Link {
        name,
        value: String::new(),
    };
    Item::new(line, name).key(name).into()
}

fn page(manual: bool) -> List<'static, &'static str> {
    let tall = Item::new(Line::Custom, "chart").key("chart");
    let manual = if manual {
        vec![link("date"), link("time")]
    } else {
        Vec::new()
    };
    Node::column(vec![
        link("first"),
        Node::paragraph("Two\nlines".into(), Tone::Muted, &Measure::default()),
        Node::column(manual),
        Node::line(tall, 200.),
        link("last"),
    ])
    .list(point(30., 120.), 660.)
}

#[test]
fn lines_of_any_height_follow_each_other_and_empty_columns_take_no_space() {
    let tops =
        |list: &List<_>| -> Vec<_> { (0..list.items.len()).map(|i| list.row(i).min.y).collect() };
    assert_eq!(tops(&page(false)), [120., 220., 308., 528.]);
    assert_eq!(tops(&page(true)), [120., 220., 308., 408., 508., 728.]);
    assert_eq!(page(false).row(2), Area::new(30., 308., 660., 200.));
    // 528 + 80 is the bottom of the last row.
    assert_eq!(page(false).bottom(), 608.);
}

#[test]
fn taps_and_scrolling_use_the_same_places() {
    let still = page(false);
    let tap =
        |list: &List<'static, &'static str>, y| list.tap(point(360., y), point(360., y)).copied();
    assert_eq!(tap(&still, 130.), Some("first"));
    assert_eq!(tap(&still, 240.), None); // The paragraph.
    assert_eq!(tap(&still, 500.), Some("chart"));
    assert_eq!(tap(&still, 518.), None); // The gap.
    assert_eq!(still.tap(point(360., 500.), point(360., 540.)), None);

    let moved = page(true).scrolled(Area::new(30., 120., 660., 600.), 200.);
    assert_eq!(moved.row(4).min.y, 308.);
    assert_eq!(tap(&moved, 130.), Some("date"));
    assert_eq!(tap(&moved, 100.), None); // Above the scrolling area.
    assert_eq!(tap(&moved, 400.), Some("chart"));
    assert_eq!(tap(&moved, 600.), Some("last"));
    assert_eq!(moved.scroll_limit(), 88.);
    assert_eq!(still.scroll_limit(), 0.);
}

#[test]
fn lines_of_any_height_slide_when_a_column_fills() {
    let ms = Duration::from_millis;
    let mut rows = Rows::default();
    rows.change(&page(false), &page(true), ms(0));
    assert_eq!(rows.place(Some("first"), ms(0)), (0., 1.));
    assert_eq!(rows.place(Some("date"), ms(0)), (0., 0.));
    for key in ["chart", "last"] {
        assert_eq!(rows.place(Some(key), ms(0)), (-200., 1.));
        assert_eq!(rows.place(Some(key), ms(400)), (0., 1.));
    }
}
