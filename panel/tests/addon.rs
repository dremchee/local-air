//! The panel drives the test add-on through its pipes.
use air_display::{
    input::geometry::point,
    nav::Page,
    services::addon::{Host, Installed},
    settings,
    touch::Pointer,
    Preview, SIDE,
};
use std::path::Path;
use std::time::{Duration, Instant};

const START: Duration = Duration::from_secs(20);

struct Panel {
    ui: Preview,
    host: Host,
    pixels: Vec<[u8; 4]>,
    /// The time of the last swipe in milliseconds.
    clock: u64,
}

impl Panel {
    /// Let the add-on answer and draw the display.
    fn settle(&mut self, name: &str) -> Vec<[u8; 4]> {
        // The first start of a new program can take seconds.
        let until = Instant::now() + START;
        while self.ui.app.addons.open().manifest.is_none() {
            assert!(Instant::now() < until, "the add-on did not start");
            self.host.pump(&mut self.ui.app);
            std::thread::sleep(Duration::from_millis(5));
        }
        let until = Instant::now() + Duration::from_millis(600);
        while Instant::now() < until {
            self.host.pump(&mut self.ui.app);
            std::thread::sleep(Duration::from_millis(5));
        }
        // The guest may have replied with a new page after the last input.
        self.clock += 600;
        self.ui.app.tick_ui(Duration::from_millis(self.clock));
        self.ui.render(&mut self.pixels).unwrap();
        assert_eq!(self.ui.app.addons.open().error, None);
        save(name, &self.pixels);
        self.pixels.clone()
    }

    fn tap(&mut self, x: f32, y: f32) {
        for down in [true, false] {
            self.ui.app.input(Pointer::button(x, y, down));
        }
    }

    /// The add-on has a page of its own left of the summary.
    fn swipe_home(&mut self) {
        self.ui.app.screen.unix = 1_797_349_260;
        self.settle("sensors");
        for (from, to, page) in [
            (100., 620., Page::Summary),
            (100., 620., Page::AddonHome(0)),
        ] {
            self.swipe(from, to);
            assert_eq!(self.ui.app.navigation.page, page);
        }
        let home = self.settle("home");
        self.swipe(620., 100.);
        assert_eq!(self.ui.app.navigation.page, Page::Summary);
        assert!(self.settle("summary") != home);
    }

    fn swipe(&mut self, from: f32, to: f32) {
        self.clock += 1000;
        let at = |ms| Duration::from_millis(ms);
        let app = &mut self.ui.app;
        app.input_at(Pointer::button(from, 400., true), at(self.clock));
        app.input_at(Pointer::Move(point(to, 400.)), at(self.clock + 100));
        app.input_at(Pointer::button(to, 400., false), at(self.clock + 200));
        // The slide ends.
        self.clock += 2000;
        app.tick_ui(at(self.clock));
    }

    fn tap_row(&mut self, index: usize) {
        let at = settings::row(index).center();
        self.tap(at.x, at.y);
    }
}

#[test]
#[ignore = "needs: cargo build -p air-addon --example pulse"]
fn the_add_on_has_a_screen_settings_and_a_screensaver() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../target/debug/examples/pulse"
    );
    // An earlier run may have left changed settings.
    let _ = std::fs::remove_file(format!("{path}.settings"));
    let mut panel = Panel {
        ui: Preview::new().unwrap(),
        host: Host::new(path.into()),
        pixels: vec![[0; 4]; SIDE * SIDE],
        clock: 0,
    };
    panel.ui.app.navigation.page = Page::Menu;
    let scroll_to_end = |panel: &mut Panel| {
        panel.ui.app.input(Pointer::Down(point(220., 680.)));
        panel.ui.app.input(Pointer::Move(point(220., 90.)));
        panel.ui.app.input(Pointer::Up(point(220., 90.)));
        panel.ui.app.navigation.scroll
    };
    let initial = scroll_to_end(&mut panel);
    panel.ui.render(&mut panel.pixels).unwrap();
    let without = panel.pixels.clone();
    // The first answer of a new program is slow. The tile appears once it
    // said what it has.
    panel.settle("start");
    let scroll = scroll_to_end(&mut panel);
    assert_eq!(scroll, initial);
    assert!(panel.settle("menu") != without);
    panel.ui.app.navigation.page = Page::Sensors;
    panel.swipe_home();
    panel.ui.app.navigation.page = Page::Menu;
    panel.ui.app.navigation.scroll = scroll;
    // Add-ons fill the last cell next to About.
    panel.tap(530., 650.);
    // The tile leads to the list, also with one add-on.
    assert_eq!(panel.ui.app.navigation.page, Page::Addons);
    panel.settle("list");
    panel.tap_row(0);
    assert_eq!(panel.ui.app.navigation.page, Page::AddonMenu);
    let rows = panel.settle("rows");

    panel.tap_row(0);
    assert_eq!(panel.ui.app.navigation.page, Page::Addon(0));
    let screen = panel.settle("screen");
    panel.tap(360., 500.);
    assert!(panel.settle("tapped") != screen);
    panel.tap(55., 55.);
    assert_eq!(panel.ui.app.navigation.page, Page::AddonMenu);

    // The toggle and the next option.
    for index in 1..3 {
        panel.tap_row(index);
    }
    std::thread::sleep(Duration::from_millis(300));
    panel.ui.app.tick_ui(Duration::from_secs(5));
    assert!(panel.settle("changed") != rows);
    // The screensaver is the last one of the list, after the built-in ones.
    assert!(!panel.ui.app.addon_saver_active());
    panel.ui.app.navigation.page = Page::Saver;
    panel.ui.app.navigation.scroll = 0.;
    let builtin = panel.settle("savers");
    panel.tap_row(1);
    assert_eq!(panel.ui.app.navigation.page, Page::SaverStyle);
    panel.tap_row(4);
    panel.tap(60., 60.);
    assert_eq!(panel.ui.app.navigation.page, Page::Saver);
    assert!(panel.ui.app.addon_saver_active());
    std::thread::sleep(Duration::from_millis(300));
    panel.ui.app.tick_ui(Duration::from_secs(5));
    assert!(panel.settle("chosen") != builtin);
    // No built-in settings should be exposed for an add-on.
    panel.tap_row(2);
    assert_eq!(panel.ui.app.navigation.page, Page::Saver);
    panel.tap_row(5);
    assert_eq!(panel.ui.app.screen.mode, air_display::screen::Mode::Saver);
    // Drawing moves the fade to the screensaver.
    for seconds in 6..10 {
        panel.ui.app.tick_ui(Duration::from_secs(seconds));
        panel.ui.render(&mut panel.pixels).unwrap();
    }
    let saver = panel.settle("saver");
    // The title of the page is gone, the screensaver has the whole display.
    let title = |frame: &[[u8; 4]]| frame[..120 * SIDE].to_vec();
    assert!(title(&saver) != title(&rows));
}

fn save(name: &str, pixels: &[[u8; 4]]) {
    if let Ok(dir) = std::env::var("SHOTS") {
        let rgb: Vec<u8> = pixels.iter().flat_map(|p| [p[2], p[1], p[0]]).collect();
        std::fs::write(format!("{dir}/{name}.rgb"), rgb).unwrap();
    }
}

#[test]
#[ignore = "needs `cargo build -p air-addon --example pulse`"]
fn the_settings_of_an_add_on_outlive_the_panel() {
    let dir = std::env::temp_dir().join(format!("local-air-settings-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("addon");
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/debug/examples/pulse"),
        &file,
    )
    .unwrap();
    let start = |ui: &mut Preview| {
        let mut host = Host::new(file.clone());
        let until = Instant::now() + START;
        while ui.app.addons.open().manifest.is_none() {
            assert!(Instant::now() < until, "{:?}", ui.app.addons.open().error);
            host.pump(&mut ui.app);
            std::thread::sleep(Duration::from_millis(10));
        }
        host
    };
    let span = |ui: &Preview| {
        let manifest = ui.app.addons.open().manifest.as_ref().unwrap();
        ui.app.addons.open().value(&manifest.settings[1])
    };
    let mut ui = Preview::new().unwrap();
    let mut host = start(&mut ui);
    assert_eq!(span(&ui), 1);
    ui.app.addons.open_mut().change(1);
    host.pump(&mut ui.app);
    let mut ui = Preview::new().unwrap();
    let _host = start(&mut ui);
    assert_eq!(span(&ui), 2);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
#[ignore = "needs: cargo build -p air-addon --examples"]
fn several_installed_add_ons_run_side_by_side() {
    let addons = std::env::temp_dir().join(format!("local-air-installed-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&addons);
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/debug/examples");
    let put = |folder: &str, example: &str| {
        let folder = addons.join(folder);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::copy(examples.join(example), folder.join("addon")).unwrap();
    };
    let mut ui = Preview::new().unwrap();
    ui.app.screen.unix = 1_797_349_260;
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    let mut installed = Installed::new(addons.clone());
    assert!(!installed.pump(&mut ui.app));
    assert!(installed.deadline().is_none());
    put("pulse", "pulse");
    put("gallery", "gallery");
    // The panel looks for new files once a second.
    let mut wait = |ui: &mut Preview, installed: &mut Installed, time| {
        let until = Instant::now() + Duration::from_millis(time);
        while Instant::now() < until {
            installed.pump(&mut ui.app);
            std::thread::sleep(Duration::from_millis(5));
        }
        ui.render(&mut pixels).unwrap();
        pixels.clone()
    };
    let tap = |ui: &mut Preview, x, y| {
        for down in [true, false] {
            ui.app.input(Pointer::button(x, y, down));
        }
    };
    let until = Instant::now() + START;
    let started = |ui: &Preview, id| {
        let addon = ui.app.addons.get(id);
        addon.is_some_and(|addon| addon.manifest.is_some())
    };
    while !(started(&ui, "pulse") && started(&ui, "gallery")) && Instant::now() < until {
        wait(&mut ui, &mut installed, 100);
    }
    for id in ["pulse", "gallery"] {
        let addon = ui.app.addons.get(id).unwrap();
        assert!(addon.manifest.is_some(), "{:?}", addon.error);
    }
    // One tile in the settings leads to the list of them.
    ui.app.navigation.page = Page::Addons;
    let list = wait(&mut ui, &mut installed, 300);
    save("addons", &list);
    let row = settings::row(0).center();
    tap(&mut ui, row.x, row.y);
    assert_eq!(ui.app.navigation.page, Page::AddonMenu);
    assert_eq!(ui.app.addons.open().id, "gallery");
    assert!(wait(&mut ui, &mut installed, 300) != list);
    tap(&mut ui, 55., 55.);
    assert_eq!(ui.app.navigation.page, Page::Addons);
    // Removing the open one leaves its pages.
    let row = settings::row(0).center();
    tap(&mut ui, row.x, row.y);
    std::fs::remove_dir_all(addons.join("gallery")).unwrap();
    wait(&mut ui, &mut installed, 1500);
    assert!(ui.app.addons.get("gallery").is_none());
    assert_eq!(ui.app.navigation.page, Page::Sensors);
    assert!(ui.app.addons.get("pulse").is_some());
    std::fs::remove_dir_all(&addons).unwrap();
}

#[test]
#[ignore = "needs: cargo build -p air-addon --example gallery"]
fn back_returns_from_an_inner_page_before_it_leaves_the_screen() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../target/debug/examples/gallery"
    );
    let mut panel = Panel {
        ui: Preview::new().unwrap(),
        host: Host::new(path.into()),
        pixels: vec![[0; 4]; SIDE * SIDE],
        clock: 0,
    };
    panel.ui.app.navigation.page = Page::Addon(0);
    // The first answer of a new program is slow, then its bar slides out.
    panel.settle("start");
    let screen = panel.settle("controls");
    // The row of the network opens its page.
    let open = |panel: &mut Panel| {
        panel.tap(360., 488.);
        panel.settle("network")
    };
    let inner = open(&mut panel);
    assert!(inner != screen);
    panel.tap(55., 55.);
    assert_eq!(panel.ui.app.navigation.page, Page::Addon(0));
    assert!(panel.settle("returned") == screen);
    // A swipe does what the arrow does.
    assert!(open(&mut panel) == inner);
    panel.swipe(100., 620.);
    assert_eq!(panel.ui.app.navigation.page, Page::Addon(0));
    assert!(panel.settle("swiped") == screen);
    panel.tap(55., 55.);
    assert_eq!(panel.ui.app.navigation.page, Page::AddonMenu);
}

#[test]
#[ignore = "needs: cargo build -p air-addon --example gallery"]
fn a_text_typed_on_the_keyboard_reaches_the_add_on() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../target/debug/examples/gallery"
    );
    let mut panel = Panel {
        ui: Preview::new().unwrap(),
        host: Host::new(path.into()),
        pixels: vec![[0; 4]; SIDE * SIDE],
        clock: 0,
    };
    panel.ui.app.navigation.page = Page::Addon(0);
    panel.settle("start");
    panel.settle("controls");
    panel.tap(360., 488.);
    let empty = panel.settle("unnamed");
    // The row of the name opens the keyboard.
    panel.tap(360., 160.);
    panel.settle("keyboard");
    assert_eq!(panel.ui.app.navigation.page, Page::AddonInput(0));
    // Back leaves the name as it was.
    panel.tap(55., 55.);
    assert_eq!(panel.ui.app.navigation.page, Page::Addon(0));
    assert!(panel.settle("left") == empty);
    panel.tap(360., 160.);
    panel.settle("keyboard");
    // The first key of the top row, then the key that submits.
    panel.tap(60., 314.);
    panel.settle("typed");
    panel.tap(600., 666.);
    assert_eq!(panel.ui.app.navigation.page, Page::Addon(0));
    assert!(panel.settle("named") != empty);
}

#[test]
fn a_long_page_of_an_add_on_scrolls_to_its_last_rows() {
    let mut ui = Preview::new().unwrap();
    ui.app.addons.entry("").manifest = Some(air_addon::Manifest {
        name: "Long".into(),
        screens: (0..9).map(|i| format!("Screen {i}")).collect(),
        ..Default::default()
    });
    ui.app.navigation.page = Page::AddonMenu;
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    ui.render(&mut pixels).unwrap();
    let top = pixels.clone();
    let at = |ms| Duration::from_millis(ms);
    let app = &mut ui.app;
    app.input_at(Pointer::button(360., 600., true), at(1000));
    app.input_at(Pointer::Move(point(360., 100.)), at(1300));
    app.input_at(Pointer::button(360., 100., false), at(1600));
    app.tick_ui(at(4000));
    assert_eq!(app.navigation.scroll, 3. * settings::PITCH);
    ui.render(&mut pixels).unwrap();
    save("long", &pixels);
    assert!(pixels != top);
    // The row in the last place is the last screen.
    let last = settings::row(5).center();
    for down in [true, false] {
        ui.app.input(Pointer::button(last.x, last.y, down));
    }
    assert_eq!(ui.app.navigation.page, Page::Addon(8));
}

#[test]
#[ignore = "needs: cargo build -p air-addon --examples"]
fn keyboard_returns_to_the_requesting_home_even_with_other_add_ons() {
    let dir = std::env::temp_dir().join(format!("local-air-home-input-{}", std::process::id()));
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/debug/examples");
    let put = |name: &str, bin: &str| {
        let path = dir.join(name);
        std::fs::create_dir_all(&path).unwrap();
        std::fs::copy(examples.join(bin), path.join("addon")).unwrap();
    };
    put("a", "pulse");
    put("b", "home_input");
    let mut ui = Preview::new().unwrap();
    ui.app.screen.unix = 1_797_349_260;
    let mut installed = Installed::new(dir.clone());
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    let mut settle = |ui: &mut Preview, ms: u64| {
        let end = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < end {
            installed.pump(&mut ui.app);
            std::thread::sleep(Duration::from_millis(5));
        }
        ui.render(&mut pixels).unwrap();
        pixels.clone()
    };
    let tap = |ui: &mut Preview, x, y| {
        for down in [true, false] {
            ui.app.input(Pointer::button(x, y, down));
        }
    };
    let start = Instant::now();
    while !["a", "b"]
        .iter()
        .all(|id| ui.app.addons.get(id).is_some_and(|a| a.manifest.is_some()))
    {
        assert!(start.elapsed() < START);
        settle(&mut ui, 100);
    }
    ui.app.navigation.page = Page::AddonHome(1);
    let initial = settle(&mut ui, 400);
    tap(&mut ui, 360., 360.);
    settle(&mut ui, 400);
    assert_eq!(ui.app.navigation.page, Page::AddonHomeInput);
    assert_eq!(ui.app.addons.open().id, "b");
    tap(&mut ui, 55., 55.);
    assert_eq!(ui.app.navigation.page, Page::AddonHome(1));
    let cancelled = settle(&mut ui, 400);
    assert!(initial[120 * SIDE..] == cancelled[120 * SIDE..]);
    tap(&mut ui, 360., 360.);
    settle(&mut ui, 400);
    tap(&mut ui, 60., 314.);
    settle(&mut ui, 300);
    // Another home goes away while the user is typing.
    std::fs::remove_dir_all(dir.join("a")).unwrap();
    settle(&mut ui, 1500);
    assert!(ui.app.addons.get("a").is_none());
    tap(&mut ui, 600., 666.);
    assert_eq!(ui.app.navigation.page, Page::AddonHome(0));
    let named = settle(&mut ui, 450);
    assert!(initial[120 * SIDE..] != named[120 * SIDE..]);
    std::fs::remove_dir_all(dir).unwrap();
}
