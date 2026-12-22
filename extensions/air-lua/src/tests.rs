use super::*;
use air_package::canvas::Command;
use air_package::screen::Element;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

/// A folder that goes away with the test.
pub(crate) struct Folder(pub(crate) PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(crate) fn folder(main: &str) -> Folder {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let next = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("air-lua-{}-{next}", std::process::id()));
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    let manifest = serde_json::json!({
        "id": "home.test", "version": "1.0.0", "api": 2, "entry": "main.lua",
        "name": { "en": "Test", "ru": "Тест" },
        "requires": ["lua", "ui", "canvas", "history.open"],
        "permissions": { "sensors": ["co2", "temperature"], "actions": ["history.open"] },
    });
    std::fs::write(dir.join("manifest.json"), manifest.to_string()).unwrap();
    std::fs::write(
        dir.join("assets/icon.svg"),
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"/>"#,
    )
    .unwrap();
    std::fs::write(dir.join("main.lua"), main).unwrap();
    Folder(dir)
}

const HEAD: &str = "local air = require('air') local ui = air.ui\n";

/// An add-on whose first line is `HEAD`, so `main` begins on line 2.
fn load(main: &str) -> Result<Addon, Vec<Problem>> {
    let folder = folder(&format!("{HEAD}{main}"));
    Addon::load(&folder.0)
}

/// An add-on with one screen that returns `view`, on line 2.
fn screen(view: &str) -> Addon {
    load(&format!(
        "air.screen('main', {{ view = function(ctx) {view} end }})"
    ))
    .unwrap()
}

fn inputs(addon: &Addon, co2: Option<f64>) -> Inputs {
    let reading = Reading {
        status: if co2.is_some() {
            Status::Ok
        } else {
            Status::Stale
        },
        value: co2,
    };
    let settings = addon.package.settings.items.iter();
    Inputs {
        sensors: vec![(Sensor::Co2, reading)],
        settings: settings.map(Setting::default_value).collect(),
        russian: false,
        clock: Some(("09:30".into(), "2 March".into())),
    }
}

fn view(addon: &mut Addon, co2: Option<f64>) -> Result<Node, Vec<Problem>> {
    let inputs = inputs(addon, co2);
    addon.update(inputs, false).map_err(|p| vec![p])?;
    addon.view(0)
}

fn message(result: Result<impl Sized, Vec<Problem>>) -> String {
    let problems = result.err().expect("a problem");
    let lines: Vec<_> = problems
        .iter()
        .map(|p| format!("{} {}: {}", p.file, p.path, p.message))
        .collect();
    lines.join("\n")
}

/// The texts a screen draws and shows, in order.
fn texts(node: &Node) -> Vec<String> {
    let mut found = Vec::new();
    match &node.element {
        Element::Text { text, .. } => found.push(text.en.clone()),
        Element::Canvas(canvas) => {
            found.extend(canvas.commands.iter().filter_map(|c| match c {
                Command::Text { text, .. } => Some(text.en.clone()),
                _ => None,
            }));
        }
        _ => {}
    }
    found.extend(node.children().iter().flat_map(texts));
    found
}

fn gauge() -> Addon {
    let folder = folder(include_str!("../../../sdk/templates/lua/main.lua"));
    let manifest = include_str!("../../../sdk/templates/lua/manifest.json");
    std::fs::write(
        folder.0.join("manifest.json"),
        manifest.replace("__ID__", "home.gauge"),
    )
    .unwrap();
    Addon::load(&folder.0).unwrap()
}

#[test]
fn the_template_follows_readings_settings_and_taps() {
    let mut addon = gauge();
    assert_eq!(addon.package.settings.items[0].id, "limit");
    let node = view(&mut addon, Some(747.)).unwrap();
    assert_eq!(texts(&node), ["747", "ppm"]);
    let node = view(&mut addon, Some(1200.)).unwrap();
    assert_eq!(texts(&node), ["1200", "ppm", "Air the room"]);
    let node = view(&mut addon, Some(0.)).unwrap();
    assert_eq!(texts(&node), ["0", "ppm"]);
    let node = view(&mut addon, None).unwrap();
    assert_eq!(texts(&node), ["--", "ppm"]);

    assert!(!addon.dirty());
    addon.tap(0, "gauge", [100., 100.]).unwrap();
    assert!(addon.dirty());
    assert_eq!(texts(&addon.view(0).unwrap()), ["1000", "Limit, ppm"]);

    let mut changed = inputs(&addon, None);
    changed.settings = vec![Value::Number(800.)];
    addon.update(changed, false).unwrap();
    assert_eq!(texts(&addon.view(0).unwrap()), ["800", "Limit, ppm"]);
}

#[test]
fn a_threshold_is_logged_once_per_crossing_and_only_while_shown() {
    let mut addon = gauge();
    let mut update = |co2, shown| {
        let inputs = inputs(&addon, co2);
        addon.update(inputs, shown).unwrap();
        addon.take_log().len()
    };
    assert_eq!(update(Some(900.), true), 0);
    assert_eq!(update(Some(1100.), true), 1);
    assert_eq!(update(Some(1200.), true), 0);
    assert_eq!(update(None, true), 0);
    // Stale readings break the line between the two values.
    assert_eq!(update(Some(1100.), true), 0);
    assert_eq!(update(Some(900.), true), 0);
    assert_eq!(update(Some(1100.), false), 0);
}

#[test]
fn every_setting_and_tile_becomes_the_one_of_a_package() {
    let mut addon = load(
        "air.settings {
            on = ui.toggle { label = 'On', default = true, order = 1 },
            pick = ui.choice { label = 'Pick', default = 'b', order = 2,
                options = { { id = 'a', label = 'A' }, { id = 'b', label = 'B' } } },
            many = ui.number { label = 'Many', min = 0, max = 10, step = 1, default = 5, order = 3 },
            wake = ui.time { label = 'Wake', default = '07:30', order = 4 },
            name = ui.textInput { label = 'Name', max = 10, default = '{Bed}' },
        }
        air.quick('show', { kind = 'open', screen = 'main', icon = 'assets/icon.svg' })
        air.quick('flip', { kind = 'toggle', setting = 'on', icon = 'assets/icon.svg' })
        air.screen('main', { view = function(ctx)
            local s = ctx.settings
            return ui.text(table.concat({ tostring(s.on), s.pick, s.many, s.wake, s.name }, ' '))
        end })",
    );
    // The icon must exist when the package loads, not when it is used.
    let addon = addon.as_mut().unwrap();
    let ids: Vec<_> = addon.package.settings.items.iter().map(|s| &s.id).collect();
    assert_eq!(ids, ["on", "pick", "many", "wake", "name"]);
    assert_eq!(addon.package.manifest.quick.len(), 2);
}

#[test]
fn settings_reach_the_view_and_their_braces_stay_text() {
    let mut addon = load(
        "air.settings {
            wake = ui.time { label = 'Wake', default = '07:30' },
            name = ui.textInput { label = 'Name', max = 10, default = '{Bed}' },
        }
        air.screen('main', { view = function(ctx)
            return ui.text(ctx.settings.wake .. ' ' .. ctx.settings.name .. ' ' .. ctx.clock.time)
        end })",
    )
    .unwrap();
    let inputs = inputs(&addon, None);
    addon.update(inputs, false).unwrap();
    let node = addon.view(0).unwrap();
    let Element::Text { text, .. } = &node.element else {
        panic!("a text is expected");
    };
    let shown = air_package::screen::fill(&text.en, |_| panic!("no setting is named"));
    assert_eq!(shown, "07:30 {Bed} 09:30");
}

#[test]
fn problems_name_the_line_of_the_add_on() {
    assert_eq!(
        message(load("local x = 1 +")),
        "main.lua:2 : unexpected symbol near <eof>"
    );
    assert_eq!(
        message(load("\nair.settings { a = 1 }")),
        "main.lua:3 : setting a is not made by ui.toggle, ui.choice, ui.number, ui.time or ui.textInput"
    );
    let limit = "\n\nair.settings { a = ui.number { label = 'A', min = 0, max = 9, step = 2, default = 3 } }\nair.screen('main', { view = print })";
    assert_eq!(
        message(load(limit)),
        "main.lua:4 : default: the default must be min plus a whole number of steps, at most max"
    );
    let at = |body: &str| message(view(&mut screen(body), None));
    assert_eq!(
        at("\nreturn ui.text(ctx.sensors.co2.value + 1)"),
        "main.lua:3 view: attempt to perform arithmetic on a nil value (field 'value')"
    );
    assert_eq!(
        at("return ui.reading('pm25')"),
        "main.lua:2 view: pm25 is not in permissions.sensors of manifest.json"
    );
    assert_eq!(
        at("return ui.text(ctx.sensors.pm25.value)"),
        "main.lua:2 view: pm25 is not in permissions.sensors of manifest.json"
    );
    assert_eq!(
        at("return ui.column {\nui.text('a'),\nui.text('b', { style = 'huge' }) }"),
        "main.lua:4 : style: one of title, label, body, note"
    );
    assert_eq!(
        at("return ui.canvas { width = 100, height = 100, draw = function(c)\nc:line(0, 0, 9, 9, { color = 'red' }) end }"),
        "main.lua:3 draw: a color is #RRGGBB or #RRGGBBAA"
    );
    assert_eq!(
        at("return ui.canvas { width = 100, height = 100, draw = function(c)\nc:icon('assets/none.svg', 0, 0) end }"),
        "main.lua:3 : the file does not exist"
    );
    assert_eq!(
        at("return 5"),
        "main.lua view: view of main must return a component"
    );
    assert_eq!(
        at("ctx.locale = 'x'"),
        "main.lua:2 view: ctx cannot be changed"
    );
}

#[test]
fn a_loop_a_leak_and_a_flood_of_commands_end_with_a_problem() {
    let at = |body: &str| message(view(&mut screen(body), None));
    let time = "the callback takes too long, is there an endless loop?";
    assert!(at("while true do end").ends_with(time));
    assert!(at("while true do pcall(function() while true do end end) end").ends_with(time));
    assert!(
        at("local t = {} while true do t[#t + 1] = ('x'):rep(1000000) .. #t end")
            .ends_with("the add-on uses more than 16 MB of memory")
    );
    assert_eq!(
        at("return ui.canvas { width = 9, height = 9, draw = function(c)\nfor i = 1, 2000 do c:clear('#000000') end end }"),
        "main.lua:3 draw: at most 1024 drawing commands"
    );
    // The add-on goes on after a bad frame.
    let mut addon = screen("if ctx.sensors.co2.value then error('bad') end return ui.text('fine')");
    assert!(view(&mut addon, Some(1.)).is_err());
    assert_eq!(texts(&view(&mut addon, None).unwrap()), ["fine"]);
}

#[test]
fn an_add_on_reaches_no_files_and_no_other_code() {
    let mut addon = screen(
        "for _, name in ipairs { 'io', 'os', 'debug', 'package', 'load', 'loadfile', 'dofile', 'coroutine' } do
            if _G[name] then error(name) end
        end
        if string.dump then error('dump') end
        return ui.text(tostring(pcall(require, 'os')))",
    );
    assert_eq!(texts(&view(&mut addon, None).unwrap()), ["false"]);
}

#[test]
fn handlers_ask_for_actions_and_views_do_not() {
    let mut addon = load(
        "air.screen('main', { view = function() return ui.text('a') end,
            tap = function(ctx, event)
                if event.id == 'next' then air.open('other') air.openHistory('co2', '24h')
                else air.back() end
            end })
        air.screen('other', { view = function() air.back() end })",
    )
    .unwrap();
    assert_eq!(
        addon.tap(0, "next", [1., 2.]).unwrap(),
        [
            Action::Open(1),
            Action::OpenHistory {
                sensor: Sensor::Co2,
                period: Period::Day
            }
        ]
    );
    assert_eq!(addon.tap(0, "x", [1., 2.]).unwrap(), [Action::Back]);
    let inputs = inputs(&addon, None);
    addon.update(inputs, false).unwrap();
    assert_eq!(
        message(addon.view(1)),
        "main.lua:7 view: air.back works only in tap, show, hide and air.on handlers"
    );
}

#[test]
fn log_messages_carry_their_line_and_are_limited() {
    let mut addon = screen("\nfor i = 1, 50 do print('n', i) end return ui.text('a')");
    view(&mut addon, None).unwrap();
    let log = addon.take_log();
    assert_eq!(log.len(), LOGS);
    assert_eq!(log[0].place, "main.lua:3");
    assert_eq!(log[0].text, "n 1");
}

#[test]
fn a_check_runs_the_views_without_readings_too() {
    let folder = folder(&format!(
        "{HEAD}air.screen('main', {{ view = function(ctx)\nreturn ui.text(ctx.sensors.co2.value + 1) end }})"
    ));
    assert_eq!(
        message(check(&folder.0)),
        "main.lua:3 view: attempt to perform arithmetic on a nil value (field 'value')"
    );
}
