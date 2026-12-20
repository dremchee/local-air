use super::*;

const LIST: Grid = Grid {
    origin: pos2(30., 120.),
    columns: 1,
    cell: vec2(660., 80.),
    gap: vec2(0., 20.),
};

const MENU: Grid = Grid {
    origin: pos2(18., 120.),
    columns: 2,
    cell: vec2(333., 100.),
    gap: vec2(18., 18.),
};

#[test]
fn grid_cells_follow_the_pitch() {
    assert_eq!(
        LIST.cell(2),
        Rect::from_min_max(pos2(30., 320.), pos2(690., 400.))
    );
    assert_eq!(
        MENU.cell(3),
        Rect::from_min_max(pos2(369., 238.), pos2(702., 338.))
    );
}

#[test]
fn touches_in_gaps_and_outside_find_no_cell() {
    assert_eq!(LIST.index_at(pos2(100., 130.)), Some(0));
    assert_eq!(LIST.index_at(pos2(100., 210.)), None);
    assert_eq!(LIST.index_at(pos2(100., 230.)), Some(1));
    assert_eq!(LIST.index_at(pos2(10., 130.)), None);
    assert_eq!(LIST.index_at(pos2(100., 100.)), None);
    assert_eq!(MENU.index_at(pos2(360., 130.)), None);
    assert_eq!(MENU.index_at(pos2(400., 130.)), Some(1));
    assert_eq!(MENU.index_at(pos2(710., 130.)), None);
    assert_eq!(LIST.shifted(-100.).index_at(pos2(100., 130.)), Some(1));
}

#[test]
fn fill_children_share_what_fixed_children_leave() {
    let area = Rect::from_min_size(pos2(30., 0.), vec2(660., 80.));
    let row = Row {
        gap: 20.,
        ..Default::default()
    };
    let rects = row.place(
        area,
        &[Child::fixed(100.), Child::fill(1.), Child::fill(3.)],
    );
    assert_eq!(rects[0], Rect::from_min_max(pos2(30., 0.), pos2(130., 80.)));
    assert_eq!(
        rects[1],
        Rect::from_min_max(pos2(150., 0.), pos2(280., 80.))
    );
    assert_eq!(
        rects[2],
        Rect::from_min_max(pos2(300., 0.), pos2(690., 80.))
    );
}

#[test]
fn justify_and_align_place_children_that_do_not_fill() {
    let area = Rect::from_min_size(Pos2::ZERO, vec2(100., 400.));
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
        Rect::from_min_max(pos2(20., 110.), pos2(80., 190.))
    );
    assert_eq!(
        centered[1],
        Rect::from_min_max(pos2(30., 210.), pos2(70., 290.))
    );
    let spread = column(Justify::SpaceBetween, Align::End);
    assert_eq!(
        spread[0],
        Rect::from_min_max(pos2(40., 0.), pos2(100., 80.))
    );
    assert_eq!(
        spread[1],
        Rect::from_min_max(pos2(60., 320.), pos2(100., 400.))
    );
    let stretched = column(Justify::End, Align::Stretch);
    assert_eq!(
        stretched[1],
        Rect::from_min_max(pos2(0., 320.), pos2(100., 400.))
    );
}

#[test]
fn children_that_overflow_keep_their_size() {
    let area = Rect::from_min_size(Pos2::ZERO, vec2(100., 100.));
    let rects = Column::default().place(
        area,
        &[Child::fixed(80.), Child::fixed(80.), Child::fill(1.)],
    );
    assert_eq!(rects[1].height(), 80.);
    assert_eq!(rects[2].height(), 0.);
}
