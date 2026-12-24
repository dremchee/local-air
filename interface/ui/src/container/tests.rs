use super::*;

const LIST: Grid = Grid::new((30., 120.), 1, (660., 80.), (0., 20.));

const MENU: Grid = Grid::new((18., 120.), 2, (333., 100.), (18., 18.));

#[test]
fn grid_cells_follow_the_pitch() {
    assert_eq!(LIST.cell(2), Area::new(30., 320., 660., 80.));
    assert_eq!(MENU.cell(3), Area::new(369., 238., 333., 100.));
}

#[test]
fn touches_in_gaps_and_outside_find_no_cell() {
    assert_eq!(LIST.index_at(point(100., 130.)), Some(0));
    assert_eq!(LIST.index_at(point(100., 210.)), None);
    assert_eq!(LIST.index_at(point(100., 230.)), Some(1));
    assert_eq!(LIST.index_at(point(10., 130.)), None);
    assert_eq!(LIST.index_at(point(100., 100.)), None);
    assert_eq!(MENU.index_at(point(360., 130.)), None);
    assert_eq!(MENU.index_at(point(400., 130.)), Some(1));
    assert_eq!(MENU.index_at(point(710., 130.)), None);
    assert_eq!(LIST.shifted(-100.).index_at(point(100., 130.)), Some(1));
}

#[test]
fn fill_children_share_what_fixed_children_leave() {
    let area = Area::new(30., 0., 660., 80.);
    let row = Row {
        gap: 20.,
        ..Default::default()
    };
    let rects = row.place(
        area,
        &[Child::fixed(100.), Child::fill(1.), Child::fill(3.)],
    );
    assert_eq!(rects[0], Area::between(point(30., 0.), point(130., 80.)));
    assert_eq!(rects[1], Area::between(point(150., 0.), point(280., 80.)));
    assert_eq!(rects[2], Area::between(point(300., 0.), point(690., 80.)));
}

#[test]
fn justify_and_align_place_children_that_do_not_fill() {
    let area = Area::new(0., 0., 100., 400.);
    let children = [Child::fixed(80.).cross(60.), Child::fixed(80.).cross(40.)];
    let column = |justify, align| {
        Column {
            gap: 20.,
            justify,
            align,
        }
        .place(area, &children)
    };
    let centered = column(Justify::Center, Align::Center);
    assert_eq!(
        centered[0],
        Area::between(point(20., 110.), point(80., 190.))
    );
    assert_eq!(
        centered[1],
        Area::between(point(30., 210.), point(70., 290.))
    );
    let spread = column(Justify::SpaceBetween, Align::End);
    assert_eq!(spread[0], Area::between(point(40., 0.), point(100., 80.)));
    assert_eq!(
        spread[1],
        Area::between(point(60., 320.), point(100., 400.))
    );
    let stretched = column(Justify::End, Align::Stretch);
    assert_eq!(
        stretched[1],
        Area::between(point(0., 320.), point(100., 400.))
    );
}

#[test]
fn children_that_overflow_keep_their_size() {
    let area = Area::new(0., 0., 100., 100.);
    let rects = Column::default().place(
        area,
        &[Child::fixed(80.), Child::fixed(80.), Child::fill(1.)],
    );
    assert_eq!(rects[1].height(), 80.);
    assert_eq!(rects[2].height(), 0.);
}
