use super::*;

#[test]
fn pictures_that_do_not_fit_a_frame_go_with_the_next_one() {
    let mut memory = Memory::default();
    let each = wire::FRAME_PIXELS / 2;
    let mut first = Canvas::new(0, Vec::new(), &mut memory);
    assert_eq!(
        [1, 2, 3].map(|key| first.keep(key, each)),
        [true, true, false]
    );
    assert_eq!(first.repaint_ms, 0);
    let mut second = Canvas::new(1, Vec::new(), &mut memory);
    assert_eq!(
        [1, 2, 3].map(|key| second.keep(key, each)),
        [false, false, true]
    );
    assert_eq!(second.repaint_ms, wire::NEVER);
}

#[test]
fn a_tap_presses_the_button_under_it_even_across_frames() {
    let mut down = Memory::default();
    let mut first = Canvas::new(0, vec![Touch::Down(100., 100.)], &mut down);
    assert!(!first.button(0., 0., 200., 200., "a"));
    let mut second = Canvas::new(1, vec![Touch::Up(105., 100.)], &mut down);
    assert!(second.button(0., 0., 200., 200., "a"));
    assert!(!second.button(300., 0., 200., 200., "b"));
}

#[test]
fn a_slider_and_a_list_follow_the_finger() {
    let mut memory = Memory::default();
    let mut value = 0.;
    let mut frame = Canvas::new(0, vec![Touch::Down(100., 50.)], &mut memory);
    assert!(frame.slider(0., 50., 200., &mut value, 0., 10.));
    assert_eq!(value, 5.);
    let mut frame = Canvas::new(1, vec![Touch::Move(150., 90.)], &mut memory);
    assert!(frame.slider(0., 50., 200., &mut value, 0., 10.));
    assert_eq!(value, 7.5);
    assert_eq!(frame.drag(0., 0., 200., 100.), [50., 40.]);
    // A finger that went down elsewhere is not its own.
    assert_eq!(frame.drag(300., 0., 200., 100.), [0., 0.]);
    let frame = Canvas::new(2, vec![Touch::Up(150., 90.)], &mut memory);
    assert_eq!(frame.tap(), None);
    let frame = Canvas::new(3, Vec::new(), &mut memory);
    assert_eq!(frame.finger(), None);
}

#[test]
fn a_picture_is_sent_once_and_text_is_measured() {
    let mut memory = Memory::default();
    memory.metrics.body = vec![('a', 0.5), ('n', 0.6)];
    let image = Image::new(1, 1, vec![255; 4]).unwrap();
    assert!(Image::new(1, 2, vec![255; 4]).is_none());
    for first in [true, false] {
        let mut frame = Canvas::new(0, Vec::new(), &mut memory);
        frame.image(&image, 0., 0., 10., 10., Color::WHITE);
        let sent = matches!(
            &frame.draws[0],
            Draw::Image {
                pixels: Some(_),
                ..
            }
        );
        assert_eq!(sent, first);
        // `?` is not listed and counts as an `n`.
        assert_eq!(frame.width(10., "a?"), 11.);
    }
}

#[test]
fn the_pictures_drawn_longest_ago_make_room() {
    let mut memory = Memory::default();
    // A megabyte each, so the panel keeps 32.
    let picture = |n: u8| Image::new(512, 512, vec![n; 512 * 512 * 4]).unwrap();
    let mut draw = |n: u8| {
        let mut frame = Canvas::new(0, Vec::new(), &mut memory);
        frame.image(&picture(n), 0., 0., 10., 10., Color::WHITE);
        let dropped = frame.draws.iter().find_map(|draw| match draw {
            Draw::Drop { key } => Some(*key),
            _ => None,
        });
        let sent = matches!(
            frame.draws.last(),
            Some(Draw::Image {
                pixels: Some(_),
                ..
            })
        );
        (sent, dropped)
    };
    for n in 0..32 {
        assert_eq!(draw(n), (true, None));
    }
    assert_eq!(draw(0), (false, None));
    assert_eq!(draw(32), (true, Some(picture(1).key)));
    assert_eq!(draw(1), (true, Some(picture(2).key)));
}

#[test]
fn a_tap_turns_a_switch() {
    let mut memory = Memory::default();
    let touches = vec![Touch::Down(10., 10.), Touch::Up(10., 10.)];
    let mut on = false;
    assert!(Canvas::new(0, touches, &mut memory).toggle(0., 0., &mut on));
    assert!(on);
}

#[test]
fn a_tween_moves_to_its_target_and_rests() {
    let mut memory = Memory::default();
    let mut tween = Tween::new(100.);
    let over = Duration::from_millis(200);
    let mut frame = |now, target| {
        let mut canvas = Canvas::new(now, Vec::new(), &mut memory);
        let value = canvas.ease(&mut tween, target, over);
        (value, canvas.repaint_ms != wire::NEVER)
    };
    assert_eq!(frame(0, 100.), (100., false));
    assert_eq!(frame(1000, 200.), (100., true));
    assert_eq!(frame(1100, 200.), (187.5, true));
    // Turned back half way, it starts from where it is.
    assert_eq!(frame(1100, 100.), (187.5, true));
    assert_eq!(frame(1300, 100.), (100., false));
}

#[test]
fn pages_open_over_each_other_and_close() {
    let mut memory = Memory::default();
    let mut frame = Canvas::new(0, Vec::new(), &mut memory);
    frame.open(1, "One");
    // This frame still draws the page it began with.
    assert_eq!(frame.route(), 0);
    let mut frame = Canvas::new(1, Vec::new(), &mut memory);
    assert_eq!(frame.route(), 1);
    frame.open(2, "Two");
    assert_eq!(Canvas::new(2, Vec::new(), &mut memory).route(), 2);
    let mut frame = Canvas::new(3, vec![Touch::Back], &mut memory);
    assert_eq!(frame.route(), 1);
    frame.back();
    assert_eq!(Canvas::new(4, Vec::new(), &mut memory).route(), 0);
}

#[test]
fn a_swipe_is_no_tap() {
    let touches = vec![
        Touch::Down(100., 100.),
        Touch::Move(400., 100.),
        Touch::Up(100., 100.),
    ];
    assert_eq!(Canvas::new(0, touches, &mut Memory::default()).tap(), None);
}
