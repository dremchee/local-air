use super::*;
use crate::addon::Addon as Simulated;
use air_display::{app::packages::ScreenTap, touch::Pointer, KEYS};
use serde_json::json;
use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

/// The Lua template in the simulator, in a folder that goes away.
struct Bench {
    dir: PathBuf,
    ui: Preview,
    addon: Simulated,
    now: Instant,
}

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// Not a test: the process that runs the add-ons of the tests below.
#[test]
#[ignore = "the other tests start it"]
fn worker_process() {
    let _ = air_lua::serve();
}

const TEMPLATE: &str = include_str!("../../../../../sdk/templates/lua/main.lua");

impl Bench {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("program-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let manifest = include_str!("../../../../../sdk/templates/lua/manifest.json");
        let id = format!("test.{name}{}", std::process::id());
        fs::write(
            dir.join("manifest.json"),
            manifest.replace("__ID__", &id).replace("__NAME__", "Air"),
        )
        .unwrap();
        fs::write(dir.join("main.lua"), TEMPLATE).unwrap();
        let mut bench = Self {
            addon: Simulated::new(dir.clone()),
            dir,
            ui: Preview::new().unwrap(),
            now: Instant::now(),
        };
        bench.co2(Some(747.));
        bench.poll();
        bench
    }

    /// Let time pass until the add-on has nothing left to answer. True when
    /// the display may have changed.
    fn poll(&mut self) -> bool {
        self.now += Duration::from_secs(1);
        let mut changed = self.addon.poll(&mut self.ui, self.now);
        let start = Instant::now();
        while self.addon.busy() {
            assert!(start.elapsed() < Duration::from_secs(30), "no answer");
            std::thread::sleep(Duration::from_millis(1));
            // The simulated time stands still, so nobody is late.
            changed |= self.addon.poll(&mut self.ui, self.now);
        }
        changed
    }

    fn save(&mut self, main: &str) {
        fs::write(self.dir.join("main.lua"), main).unwrap();
        self.poll();
    }

    fn co2(&mut self, value: Option<f64>) {
        let status = if value.is_some() { "collecting" } else { "stale" };
        let mut sensors = serde_json::Map::new();
        for key in KEYS {
            sensors.insert(key.into(), json!({ "status": "collecting", "value": 20.0 }));
        }
        sensors["co2"] = json!({ "status": status, "value": value });
        let state = json!({ "version": 1, "now_ms": 86_400_000, "sensors": sensors });
        self.ui.app.observe(&state).unwrap();
    }

    /// The texts the main screen draws in its canvas.
    fn drawn(&self) -> Vec<String> {
        let package = &self.ui.app.packages.installed[0].package;
        package
            .visible_texts()
            .into_iter()
            .filter(|(_, path, _)| path.contains("/canvas/") && path.ends_with("/en"))
            .map(|(_, _, text)| text.to_owned())
            .collect()
    }

    fn open(&mut self) {
        self.ui.app.open_package_screen(at(0));
        self.poll();
        self.paint();
    }

    fn paint(&mut self) {
        let mut pixels = vec![[0; 4]; 720 * 720];
        self.ui.render(&mut pixels).unwrap();
    }

    fn events(&self) -> Vec<String> {
        let log = self.addon.log.iter();
        log.map(|entry| format!("{}|{}", entry.event, entry.details))
            .collect()
    }
}

#[test]
fn a_lua_screen_follows_the_readings() {
    let mut bench = Bench::new("follow");
    assert_eq!(bench.drawn(), ["747", "ppm"], "{:?}", bench.events());
    bench.co2(Some(1250.));
    assert!(bench.poll());
    assert_eq!(bench.drawn(), ["1250", "ppm"]);
    bench.co2(None);
    bench.poll();
    assert_eq!(bench.drawn(), ["--", "ppm"]);
    assert!(!bench.poll(), "nothing changed");
}

#[test]
fn a_tap_on_the_drawing_reaches_the_add_on() {
    let mut bench = Bench::new("tap");
    bench.open();
    for pointer in [
        Pointer::Down((360., 270.).into()),
        Pointer::Up((360., 270.).into()),
    ] {
        bench.ui.app.input(pointer);
    }
    assert_eq!(bench.ui.app.packages.taps.len(), 1);
    assert!(bench.poll());
    assert_eq!(bench.drawn(), ["1000", "Limit, ppm"]);
    // Outside the gauge nothing happens.
    let aside = (20., 270.).into();
    bench.ui.app.packages.taps.push(ScreenTap {
        at: at(0),
        start: aside,
        end: aside,
    });
    assert!(!bench.poll());
}

#[test]
fn a_broken_edit_keeps_the_last_screen_and_the_page() {
    let mut bench = Bench::new("broken");
    bench.open();
    let page = bench.ui.app.navigation.page;
    bench.save(&TEMPLATE.replace("return ui.column(rows)", "return ui.column(rows"));
    assert_eq!(bench.drawn(), ["747", "ppm"]);
    let events = bench.events();
    let last = events.last().unwrap();
    assert!(last.starts_with("Load failed, main.lua:"), "{last}");
    bench.save(&TEMPLATE.replace("\"ppm\"", "\"parts\""));
    assert_eq!(bench.drawn(), ["747", "parts"]);
    assert_eq!(bench.ui.app.navigation.page, page);
    assert!(bench.events().last().unwrap().starts_with("Reloaded|"));
}

#[test]
fn an_error_while_running_is_reported_once_with_its_line() {
    let mut bench = Bench::new("error");
    bench.save(
        "local air = require('air')
air.screen('main', { view = function(ctx)
    air.log('co2', ctx.sensors.co2.value)
    return air.ui.text('Twice ' .. ctx.sensors.co2.value * 2)
end })",
    );
    let before = bench.events().len();
    bench.co2(None);
    bench.poll();
    bench.co2(Some(800.));
    bench.poll();
    assert_eq!(
        bench.events()[before..],
        [
            "main.lua:3|co2 nil",
            "Error, main.lua:4|view: attempt to perform arithmetic on a nil value (field 'value')",
            "main.lua:3|co2 800.0",
            "Running again|",
        ]
    );
}

#[test]
fn a_text_the_panel_cannot_draw_names_its_line() {
    let mut bench = Bench::new("glyph");
    bench.save("local ui = require('air').ui\nrequire('air').screen('main', { view = function()\nreturn ui.text('\\u{1F600}') end })");
    let events = bench.events();
    assert!(events.last().unwrap().contains("main.lua:3|"), "{events:?}");
}

#[test]
fn a_hung_add_on_leaves_the_display_alone() {
    let mut bench = Bench::new("hang");
    bench.save(
        "local air = require('air')
air.screen('main', { view = function(ctx)
    if ctx.sensors.co2.value > 5000 then
        string.find(string.rep('a', 60), string.rep('.-', 30) .. 'b')
    end
    return air.ui.text('CO2 ' .. ctx.sensors.co2.value)
end })",
    );
    let package = |bench: &Bench| bench.ui.app.packages.installed[0].package.clone();
    let shown = package(&bench);
    bench.co2(Some(6000.));
    bench.now += Duration::from_secs(1);
    // Asking does not wait and the display still draws.
    let asked = Instant::now();
    bench.addon.poll(&mut bench.ui, bench.now);
    assert!(asked.elapsed() < Duration::from_secs(1));
    assert!(bench.addon.busy());
    bench.paint();
    assert_eq!(package(&bench), shown);
    bench.co2(Some(800.));
    bench.poll();
    let events = bench.events();
    assert_eq!(
        events[events.len() - 2..],
        [
            "Stopped, starting again, main.lua:4|the add-on takes too long and was stopped",
            "Running again|",
        ]
    );
    assert_ne!(package(&bench), shown);
}
