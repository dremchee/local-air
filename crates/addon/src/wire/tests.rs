use super::*;

fn frame() -> Frame {
    let color = Color([1, 2, 3, 4]);
    Frame {
        repaint_ms: 40,
        draws: vec![
            Draw::Text {
                at: [1., 2.],
                size: 30.,
                color,
                align: Align::Right,
                font: Font::Digits,
                width: 100.,
                text: "600".into(),
            },
            Draw::Rect {
                rect: [1., 2., 3., 4.],
                radius: 5.,
                stroke: 0.,
                color,
            },
            Draw::Circle {
                center: [1., 2.],
                radius: 3.,
                stroke: 1.,
                color,
            },
            Draw::Line {
                points: vec![[1., 2.], [3., 4.]],
                stroke: 2.,
                color,
            },
            Draw::Polygon {
                points: vec![[1., 2.], [3., 4.], [5., 6.]],
                color,
            },
            Draw::Clip {
                rect: [1., 2., 3., 4.],
            },
            Draw::Image {
                key: 7,
                rect: [1., 2., 3., 4.],
                tint: color,
                pixels: Some(Pixels {
                    width: 1,
                    height: 2,
                    rgba: vec![9; 8],
                }),
            },
            Draw::Shader {
                key: 8,
                rect: [1., 2., 3., 4.],
                side: 360,
                values: [1., 2., 3., 4.],
                source: Some("void main(){}".into()),
            },
            Draw::Page {
                title: "Details".into(),
            },
            Draw::Drop { key: 7 },
            Draw::Ask {
                id: 3,
                title: "Name".into(),
                value: "Home".into(),
                keys: Keys::Secret,
            },
        ],
    }
}

#[test]
fn messages_survive_the_trip() {
    let input = Input {
        now_ms: 5,
        view: View::Screen(1),
        touches: vec![Touch::Down(1., 2.), Touch::Cancel, Touch::Back],
        text: Some((3, "Дом".into())),
        metrics: Some(Metrics {
            body: vec![('ж', 0.6)],
            digits: vec![('1', 0.4)],
        }),
        data: Data {
            locale: "ru".into(),
            time: Some(1_798_000_000),
            readings: vec![Reading {
                key: "co2".into(),
                value: Some(600.),
                text: "600".into(),
                unit: "ppm".into(),
            }],
            values: vec![("chart".into(), 1)],
            history: vec![("co2".into(), vec![Some(1.), None])],
            weather: Some(Weather {
                city: "Oslo".into(),
                temp: -3.,
                sky: Sky::Snow,
                range: Some((-5., 1.)),
                uv: Some(2),
                aqi: None,
            }),
        },
    };
    let mut bytes = Vec::new();
    input.write(&mut bytes, VERSION).unwrap();
    frame().write(&mut bytes).unwrap();
    let mut read = &bytes[..];
    assert_eq!(Input::read(&mut read).unwrap(), input);
    assert_eq!(Frame::read(&mut read).unwrap(), frame());
}

#[test]
fn a_time_splits_into_its_date() {
    let date = |time| {
        let data = Data {
            time: Some(time),
            ..Default::default()
        };
        data.date().unwrap()
    };
    let start = date(0);
    assert_eq!((start.year, start.month, start.day), (1970, 1, 1));
    assert_eq!(start.weekday, 3);
    // Tuesday, 29 February 2028 at 23:59.
    let leap = date(1_835_481_540);
    assert_eq!((leap.year, leap.month, leap.day), (2028, 2, 29));
    assert_eq!((leap.weekday, leap.hour, leap.minute), (1, 23, 59));
    assert_eq!(Data::default().date(), None);
}

#[test]
fn a_manifest_survives_the_trip_and_must_fit_the_page() {
    let mut manifest = Manifest {
        history: true,
        name: "Pulse".into(),
        screens: vec!["Chart".into()],
        saver: true,
        home: true,
        settings: vec![Setting {
            key: "span".into(),
            title: "Span".into(),
            kind: Kind::Choice {
                options: vec!["1".into(), "2".into()],
                default: 1,
            },
        }],
    };
    let mut bytes = Vec::new();
    hello(&mut bytes, &manifest).unwrap();
    assert_eq!(
        read_hello(&mut &bytes[..]).unwrap(),
        (VERSION, manifest.clone())
    );
    manifest.settings[0].key = "k".repeat(MAX_LABEL + 1);
    assert!(hello(&mut bytes, &manifest).is_err());
    manifest.settings[0].key = "span".into();
    // Each is within its limit, all together are not.
    let mut long = manifest.clone();
    long.settings[0].kind = Kind::Choice {
        options: vec!["o".repeat(MAX_LABEL); MAX_OPTIONS],
        default: 0,
    };
    assert!(hello(&mut bytes, &long).is_ok());
    long.settings = vec![long.settings[0].clone(); MAX_ROWS - 1];
    assert!(hello(&mut bytes, &long).is_err());
    manifest.screens = vec!["Chart".into(); MAX_ROWS];
    assert!(hello(&mut bytes, &manifest).is_err());
}

#[test]
fn a_broken_frame_is_refused() {
    let mut bytes = Vec::new();
    let mut broken = frame();
    broken.draws = vec![broken.draws[3].clone(); MAX_DRAWS + 1];
    broken.write(&mut bytes).unwrap();
    assert!(Frame::read(&mut &bytes[..]).is_err());
    bytes.clear();
    frame().write(&mut bytes).unwrap();
    bytes.truncate(bytes.len() - 1);
    assert!(Frame::read(&mut &bytes[..]).is_err());
    assert!(Frame::read(&mut &u32::MAX.to_le_bytes()[..]).is_err());
    // Refused by its length alone, before there is memory for it.
    let length = (MAX_MESSAGE as u32 + 1).to_le_bytes();
    let refused = Frame::read(&mut &length[..]).unwrap_err();
    assert_eq!(refused.kind(), io::ErrorKind::InvalidData);
    let length = (MAX_HELLO as u32 + 1).to_le_bytes();
    let refused = read_hello(&mut &length[..]).unwrap_err();
    assert_eq!(refused.kind(), io::ErrorKind::InvalidData);
}

#[test]
fn a_frame_is_limited_as_a_whole() {
    let reads = |draw: Draw, count: usize| {
        let mut bytes = Vec::new();
        let draws = vec![draw; count];
        let repaint_ms = NEVER;
        Frame { repaint_ms, draws }.write(&mut bytes).unwrap();
        Frame::read(&mut &bytes[..]).is_ok()
    };
    let line = Draw::Line {
        points: vec![[0.; 2]; MAX_POINTS],
        stroke: 1.,
        color: Color::default(),
    };
    assert!(reads(line.clone(), MAX_FRAME_POINTS / MAX_POINTS));
    assert!(!reads(line, MAX_FRAME_POINTS / MAX_POINTS + 1));
    let page = Draw::Page {
        title: "a".repeat(MAX_TEXT),
    };
    assert!(reads(page.clone(), MAX_FRAME_TEXT / MAX_TEXT));
    assert!(!reads(page, MAX_FRAME_TEXT / MAX_TEXT + 1));
}
