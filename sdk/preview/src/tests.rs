use super::*;
use std::path::Path;

fn preview() -> Preview {
    let body = include_bytes!("../../../panel/assets/fonts/Roboto-Regular.ttf").to_vec();
    let digits = include_bytes!("../../../panel/assets/fonts/D-DINCondensed.ttf").to_vec();
    Preview::new(body, digits)
}

/// The files of the Rooms example by path.
fn rooms() -> BTreeMap<String, Vec<u8>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/rooms");
    let mut files = BTreeMap::new();
    let mut dirs = vec![root.clone()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
            } else {
                let name = path
                    .strip_prefix(&root)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned();
                files.insert(name, std::fs::read(&path).unwrap());
            }
        }
    }
    files
}

fn loaded() -> Preview {
    let mut preview = preview();
    for (path, bytes) in rooms() {
        preview.set_file(&path, bytes);
    }
    assert!(preview.load(), "{}", preview.report());
    preview
}

/// Pixels in rows `top..bottom` that differ from the background.
fn painted(pixels: &[[u8; 4]], top: usize, bottom: usize) -> usize {
    let bg = air_ui::color::BACKGROUND;
    pixels[top * SIDE..bottom * SIDE]
        .iter()
        .filter(|p| p[..3] != [bg.r(), bg.g(), bg.b()])
        .count()
}

#[test]
fn rooms_draws_its_header_and_body() {
    let mut preview = loaded();
    let pixels = preview.render().to_vec();
    assert!(painted(&pixels, 0, 120) > 500, "header");
    assert!(painted(&pixels, 130, 700) > 5000, "body");
    preview.carousel = true;
    let pixels = preview.render().to_vec();
    assert_eq!(painted(&pixels, 0, 80), 0, "no header in the carousel");
}

#[test]
fn a_toggle_changes_the_screen() {
    let mut preview = loaded();
    let before = preview.render().to_vec();
    // `compact` hides the large reading and the airing line.
    preview.toggle(0);
    let after = preview.render().to_vec();
    assert!(painted(&after, 130, 700) < painted(&before, 130, 700));
    let report = preview.report();
    assert_eq!(report["shown"]["toggles"][0]["on"], true);
}

#[test]
fn a_broken_edit_keeps_the_last_good_add_on() {
    let mut preview = loaded();
    preview.toggle(0);
    preview.set_file("settings.json", b"{".to_vec());
    assert!(!preview.load());
    let report = preview.report();
    assert_eq!(report["ok"], false);
    assert_eq!(report["errors"][0]["code"], "bad_json");
    assert_eq!(report["shown"]["id"], "home.rooms");
    // A fixed edit keeps the values of unchanged settings.
    preview.set_file("settings.json", rooms()["settings.json"].clone());
    assert!(preview.load());
    assert_eq!(preview.report()["shown"]["toggles"][0]["on"], true);
}

#[test]
fn readings_follow_the_page() {
    let host = |readings: &[Option<f64>; 5]| {
        let icons = BTreeMap::new();
        let host = PreviewHost {
            icons: &icons,
            readings,
            russian: true,
        };
        (
            host.reading("co2").unwrap(),
            host.reading("temperature").unwrap(),
        )
    };
    let (co2, temperature) = host(&[None, None, Some(1500.), None, Some(21.25)]);
    assert_eq!((co2.name.as_str(), co2.subscript), ("CO", Some("2")));
    assert_eq!(co2.value, "1500");
    assert_eq!(co2.bar, Color32::from_rgb(0xff, 0xd6, 0x00));
    assert_eq!(temperature.value, "21.2");
    assert_eq!(temperature.name, "Температура");
    let (co2, _) = host(&[None; 5]);
    assert_eq!(co2.value, "");
    assert_eq!(co2.bar, air_ui::color::READING_INACTIVE);
}
