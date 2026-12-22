//! The panel drives the test add-on through its pipes.
use air_display::{nav::Page, services::addon::Host, touch::Pointer, Preview, SIDE};
use std::time::{Duration, Instant};

#[test]
#[ignore = "needs: cargo build -p air-addon --example pulse"]
fn the_add_on_draws_and_answers_taps() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../target/debug/examples/pulse"
    );
    let mut ui = Preview::new().unwrap();
    let mut host = Host::new(path.into());
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    ui.render(&mut pixels).unwrap();
    ui.app.navigation.page = Page::Addon;
    let mut settle = |ui: &mut Preview, pixels: &mut Vec<[u8; 4]>| {
        let until = Instant::now() + Duration::from_millis(600);
        while Instant::now() < until {
            host.pump(&mut ui.app);
            std::thread::sleep(Duration::from_millis(5));
        }
        ui.render(pixels).unwrap();
        assert_eq!(ui.app.addon.error, None);
    };
    settle(&mut ui, &mut pixels);
    let first = pixels.clone();
    save("addon-first.rgb", &first);
    for down in [true, false] {
        ui.app.input(Pointer::button(360., 500., down));
    }
    settle(&mut ui, &mut pixels);
    save("addon-tapped.rgb", &pixels);
    assert!(first != pixels);
    for down in [true, false] {
        ui.app.input(Pointer::button(55., 55., down));
    }
    assert_eq!(ui.app.navigation.page, Page::Sensors);
}

fn save(name: &str, pixels: &[[u8; 4]]) {
    if let Ok(dir) = std::env::var("SHOTS") {
        let rgb: Vec<u8> = pixels.iter().flat_map(|p| [p[2], p[1], p[0]]).collect();
        std::fs::write(format!("{dir}/{name}"), rgb).unwrap();
    }
}
