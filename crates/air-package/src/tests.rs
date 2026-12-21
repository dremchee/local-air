use super::*;
use std::fs;

fn example() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../sdk/examples/rooms")
}

/// A copy of the example package in a fresh directory, changed by `edit`.
fn package(name: &str, edit: impl FnOnce(&Path)) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("air-package-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("assets")).unwrap();
    fs::create_dir_all(dir.join("screens")).unwrap();
    for file in [
        "manifest.json",
        "settings.json",
        "screens/climate.json",
        "assets/rooms.svg",
        "assets/compact.svg",
    ] {
        fs::copy(example().join(file), dir.join(file)).unwrap();
    }
    edit(&dir);
    dir
}

fn edit_json(dir: &Path, file: &str, change: impl FnOnce(&mut serde_json::Value)) {
    let path = dir.join(file);
    let mut value: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    change(&mut value);
    fs::write(path, serde_json::to_vec(&value).unwrap()).unwrap();
}

fn problems(dir: &Path) -> Vec<(&'static str, String, String)> {
    let found = Package::load(dir).unwrap_err();
    let _ = fs::remove_dir_all(dir);
    found
        .into_iter()
        .map(|p| (p.code, p.file, p.path))
        .collect()
}

fn one(code: &'static str, file: &str, path: &str) -> Vec<(&'static str, String, String)> {
    vec![(code, file.into(), path.into())]
}

#[test]
fn the_example_package_loads() {
    let package = Package::load(&example()).unwrap();
    let manifest = &package.manifest;
    assert_eq!(manifest.id, "home.rooms");
    assert_eq!(manifest.version, Version(1, 0, 0));
    assert_eq!(manifest.version.to_string(), "1.0.0");
    assert_eq!(manifest.name.get(true), "Комнаты");
    assert_eq!(package.settings.items.len(), 5);
    let shown: Vec<_> = package
        .settings
        .items
        .iter()
        .map(|s| s.show(&s.default_value(), false))
        .collect();
    assert_eq!(shown, ["", "CO2", "1000 ppm", "07:30", "Office"]);
}

#[test]
fn visible_texts_name_their_place() {
    let package = Package::load(&example()).unwrap();
    let texts = package.visible_texts();
    assert_eq!(
        texts[0],
        ("manifest.json".into(), "/name/en".into(), "Rooms")
    );
    assert!(texts.contains(&(
        "settings.json".into(),
        "/items/1/options/2/label/ru".into(),
        "Влажность"
    )));
    assert!(texts.contains(&("settings.json".into(), "/items/2/unit".into(), "ppm")));
    assert!(texts.contains(&("settings.json".into(), "/items/4/default".into(), "Office")));
}

#[test]
fn numbers_show_the_decimals_of_their_step() {
    let setting = Setting {
        id: "x".into(),
        label: Text {
            en: "X".into(),
            ru: "X".into(),
        },
        kind: Kind::Number {
            min: 0.,
            max: 5.,
            step: 0.25,
            unit: Some("°C".into()),
            default: 1.5,
        },
    };
    assert_eq!(setting.show(&setting.default_value(), false), "1.50 °C");
}

#[test]
fn a_missing_manifest_is_reported() {
    let dir = package("missing", |dir| {
        fs::remove_file(dir.join("manifest.json")).unwrap()
    });
    assert_eq!(problems(&dir), one("missing_file", "manifest.json", ""));
}

#[test]
fn another_api_is_rejected_before_its_fields_are_read() {
    let dir = package("api", |dir| {
        edit_json(dir, "manifest.json", |m| {
            m["api"] = 2.into();
            m["name"] = "not text".into();
        })
    });
    assert_eq!(
        problems(&dir),
        one("unsupported_api", "manifest.json", "/api")
    );
}

#[test]
fn misspelled_and_missing_fields_point_at_their_place() {
    let dir = package("fields", |dir| {
        edit_json(dir, "manifest.json", |m| {
            m["setings"] = "settings.json".into();
            m["name"].as_object_mut().unwrap().remove("ru");
            m["version"] = "1.0".into();
        })
    });
    assert_eq!(
        problems(&dir),
        [
            ("unknown_field", "manifest.json".into(), "/setings".into()),
            ("bad_version", "manifest.json".into(), "/version".into()),
            ("missing_field", "manifest.json".into(), "/name/ru".into()),
        ]
    );
}

#[test]
fn settings_are_checked_against_their_type() {
    let dir = package("settings", |dir| {
        edit_json(dir, "settings.json", |s| {
            let items = &mut s["items"];
            items[1]["default"] = "pm25".into();
            items[2]["default"] = 1010.into();
            items[3]["default"] = "7:30".into();
            items[4]["default"] = "a very long room name indeed".into();
            items[0]["min"] = 1.into();
        })
    });
    assert_eq!(
        problems(&dir),
        [
            (
                "unknown_field",
                "settings.json".into(),
                "/items/0/min".into()
            ),
            (
                "bad_value",
                "settings.json".into(),
                "/items/1/default".into()
            ),
            (
                "bad_value",
                "settings.json".into(),
                "/items/2/default".into()
            ),
            (
                "bad_value",
                "settings.json".into(),
                "/items/3/default".into()
            ),
            (
                "bad_value",
                "settings.json".into(),
                "/items/4/default".into()
            ),
        ]
    );
}

#[test]
fn ids_are_unique() {
    let dir = package("duplicate", |dir| {
        edit_json(dir, "settings.json", |s| {
            s["items"][1]["id"] = "compact".into()
        })
    });
    assert_eq!(
        problems(&dir),
        one("duplicate", "settings.json", "/items/1")
    );
}

#[test]
fn quick_buttons_switch_toggle_settings_only() {
    let dir = package("quick", |dir| {
        edit_json(dir, "manifest.json", |m| {
            m["quick"][1]["setting"] = "room".into()
        })
    });
    assert_eq!(
        problems(&dir),
        one("unknown_target", "manifest.json", "/quick/1")
    );
    let dir = package("open", |dir| {
        edit_json(dir, "manifest.json", |m| {
            m["quick"][0]["screen"] = "nowhere".into()
        })
    });
    assert_eq!(
        problems(&dir),
        one("unknown_target", "manifest.json", "/quick/0")
    );
}

#[test]
fn files_stay_inside_the_package() {
    let dir = package("escape", |dir| {
        edit_json(dir, "manifest.json", |m| {
            m["settings"] = "../settings.json".into()
        })
    });
    assert_eq!(problems(&dir), one("bad_path", "../settings.json", ""));
    let dir = package("absolute", |dir| {
        edit_json(dir, "manifest.json", |m| {
            m["icon"] = "/etc/passwd.svg".into()
        })
    });
    assert_eq!(problems(&dir), one("bad_path", "/etc/passwd.svg", ""));
}

#[cfg(unix)]
#[test]
fn links_are_refused() {
    let dir = package("link", |dir| {
        fs::remove_file(dir.join("assets/compact.svg")).unwrap();
        std::os::unix::fs::symlink(dir.join("assets/rooms.svg"), dir.join("assets/compact.svg"))
            .unwrap();
    });
    assert_eq!(problems(&dir), one("link", "assets/compact.svg", ""));
}

#[test]
fn large_files_and_broken_json_are_refused() {
    let dir = package("large", |dir| {
        fs::write(dir.join("settings.json"), vec![b' '; MAX_JSON as usize + 1]).unwrap()
    });
    assert_eq!(problems(&dir), one("too_large", "settings.json", ""));
    let dir = package("broken", |dir| {
        fs::write(dir.join("settings.json"), "{").unwrap()
    });
    let found = problems(&dir);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, "bad_json");
}

#[test]
fn problems_read_as_one_line() {
    let problem = Problem {
        code: "bad_value",
        file: "settings.json".into(),
        path: "/items/1/default".into(),
        message: "the id of one of the options is expected".into(),
    };
    assert_eq!(
        problem.to_string(),
        "settings.json /items/1/default: the id of one of the options is expected (bad_value)"
    );
}

#[test]
fn stored_values_round_trip_and_bad_ones_fall_back_to_defaults() {
    let package = Package::load(&example()).unwrap();
    let settings = &package.settings;
    let defaults: Vec<_> = settings.items.iter().map(|s| s.default_value()).collect();
    assert_eq!(settings.read_values(&serde_json::json!({})), defaults);
    let stored = serde_json::json!({
        "compact": true,
        "reading": "humidity",
        "limit": 1250,
        "airing": "21:05",
        "room": "Kitchen"
    });
    let values = settings.read_values(&stored);
    assert_eq!(
        values,
        [
            Value::Toggle(true),
            Value::Choice(2),
            Value::Number(1250.),
            Value::Time(21 * 60 + 5),
            Value::Text("Kitchen".into())
        ]
    );
    assert_eq!(settings.write_values(&values), stored);
    // Wrong types, removed options, numbers off the grid or out of range,
    // bad times, long text and unknown ids.
    let broken = serde_json::json!({
        "compact": "yes",
        "reading": "pressure",
        "limit": 1234,
        "airing": "25:00",
        "room": "A room name far longer than the limit",
        "gone": 1
    });
    assert_eq!(settings.read_values(&broken), defaults);
    assert_eq!(
        settings.read_values(&serde_json::json!({"limit": 2050}))[2],
        defaults[2]
    );
}

#[test]
fn numbers_step_within_their_range() {
    let package = Package::load(&example()).unwrap();
    let limit = &package.settings.items[2];
    let value = limit.default_value();
    assert_eq!(limit.number(&value).as_deref(), Some("1000"));
    assert_eq!(limit.stepped(&value, 1), Some(Value::Number(1050.)));
    assert_eq!(limit.stepped(&value, -100), Some(Value::Number(600.)));
    assert_eq!(limit.stepped(&value, 100), Some(Value::Number(2000.)));
    assert_eq!(limit.stepped(&Value::Toggle(true), 1), None);
    let fine = Setting {
        id: "fine".into(),
        label: limit.label.clone(),
        kind: Kind::Number {
            min: 0.,
            max: 1.,
            step: 0.1,
            unit: None,
            default: 0.,
        },
    };
    let mut value = fine.default_value();
    for _ in 0..3 {
        value = fine.stepped(&value, 1).unwrap();
    }
    assert_eq!(value, Value::Number(0.3));
    assert!(fine.accepts(&value));
    assert_eq!(fine.show(&value, false), "0.3");
}

#[test]
fn the_example_screen_follows_its_settings() {
    use screen::{fill, Element, Source};
    let package = Package::load(&example()).unwrap();
    let [climate] = &package.screens[..] else {
        panic!("one screen expected");
    };
    assert_eq!(climate.id, "climate");
    assert_eq!(climate.title.get(true), "Климат");
    let children = climate.body.children();
    assert_eq!(children.len(), 4);
    let Element::Reading { source, large } = children[1].element else {
        panic!("a reading expected");
    };
    assert!(large);
    let mut values: Vec<_> = package
        .settings
        .items
        .iter()
        .map(|s| s.default_value())
        .collect();
    assert_eq!(source, Source::Setting(1));
    assert_eq!(source.key(&package.settings, &values), Some("co2"));
    values[1] = Value::Choice(2);
    assert_eq!(source.key(&package.settings, &values), Some("humidity"));
    // The compact switch hides the large reading.
    assert!(children[1].shown(&values));
    values[0] = Value::Toggle(true);
    assert!(!children[1].shown(&values));
    assert!(children[2].shown(&values));
    assert_eq!(
        fill("Air it at {airing}!", |id| format!("<{id}>")),
        "Air it at <airing>!"
    );
    let texts = package.visible_texts();
    assert!(texts.contains(&("screens/climate.json".into(), "/title/ru".into(), "Климат")));
    assert!(texts.contains(&(
        "screens/climate.json".into(),
        "/body/column/children/3/row/children/1/text/value/en".into(),
        "Air it at {airing}"
    )));
}

#[test]
fn screens_point_at_their_mistakes() {
    let dir = package("screen", |dir| {
        edit_json(dir, "screens/climate.json", |s| {
            let children = &mut s["body"]["column"]["children"];
            children[0]["text"]["value"]["en"] = "{nowhere}".into();
            children[1]["unless"] = "room".into();
            children[2]["row"]["children"][0] = serde_json::json!({"reading": {"key": "co3"}});
            children[3]["size"] = 10.into();
            children[3]["fill"] = 1.into();
            s["body"]["column"]["gap"] = 100.into();
            s["body"]["column"]["children"]
                .as_array_mut()
                .unwrap()
                .push(serde_json::json!({"text": {"value": {"en": "a", "ru": "б"}}, "icon": {"file": "a.svg"}}));
        })
    });
    let file = "screens/climate.json";
    let found = problems(&dir);
    let expected = [
        ("bad_value", "/body/column/gap"),
        ("unknown_target", "/body/column/children/0/text/value/en"),
        ("unknown_target", "/body/column/children/1/unless"),
        (
            "bad_value",
            "/body/column/children/2/row/children/0/reading/key",
        ),
        ("bad_node", "/body/column/children/3"),
        ("bad_node", "/body/column/children/4"),
    ];
    for (code, path) in expected {
        assert!(
            found.contains(&(code, file.into(), path.into())),
            "{code} {path} in {found:?}"
        );
    }
    assert_eq!(found.len(), expected.len(), "{found:?}");
    let dir = package("screen-icon", |dir| {
        edit_json(dir, "screens/climate.json", |s| {
            s["body"]["column"]["children"][3]["row"]["children"][0]["icon"]["file"] =
                "assets/missing.svg".into();
        })
    });
    assert_eq!(
        problems(&dir),
        one(
            "missing_file",
            "screens/climate.json",
            "/body/column/children/3/row/children/0/icon/file"
        )
    );
}

#[test]
fn deep_and_large_screens_are_refused() {
    let mut node = serde_json::json!({"text": {"value": {"en": "a", "ru": "б"}}});
    for _ in 0..8 {
        node = serde_json::json!({"column": {"children": [node]}});
    }
    let dir = package("deep", |dir| {
        edit_json(dir, "screens/climate.json", |s| s["body"] = node)
    });
    assert!(problems(&dir).iter().any(|p| p.0 == "too_deep"));
    let many: Vec<_> = (0..60)
        .map(|_| serde_json::json!({"text": {"value": {"en": "a", "ru": "б"}}}))
        .collect();
    let dir = package("many", |dir| {
        edit_json(dir, "screens/climate.json", |s| {
            s["body"] = serde_json::json!({"column": {"children": many}})
        })
    });
    assert!(problems(&dir).iter().any(|p| p.0 == "too_many"));
}

#[test]
fn readings_keep_their_keys_and_order() {
    // Error messages and the SDK list the readings in this order.
    assert_eq!(
        crate::screen::READINGS,
        ["co2", "pm25", "tvoc", "temperature", "humidity"]
    );
}

#[test]
fn api_1_has_no_requirements_or_permissions() {
    for field in ["requires", "permissions"] {
        let dir = package(field, |dir| {
            edit_json(dir, "manifest.json", |m| m[field] = serde_json::json!([]))
        });
        assert_eq!(
            problems(&dir),
            one("unknown_field", "manifest.json", &format!("/{field}"))
        );
    }
}

#[test]
fn a_program_builds_drawings_and_literal_texts_that_files_cannot() {
    use canvas::Canvas;
    let settings = Settings::default();
    let drawing = Canvas {
        width: 100.,
        height: 50.,
        ..Default::default()
    };
    let body = serde_json::json!({ "column": { "children": [
        { "canvas": 0 },
        { "text": { "value": { "en": "{x} {{", "ru": "{x}" } } },
    ] } });
    let node = Node::build("main.lua", &body, &settings, std::slice::from_ref(&drawing)).unwrap();
    let children = node.children();
    assert_eq!(children[0].element, screen::Element::Canvas(drawing));
    let screen::Element::Text { text, .. } = &children[1].element else {
        panic!("a text is expected");
    };
    let shown = screen::fill(&text.en, |id| panic!("{id} is not a setting"));
    assert_eq!(shown, "{x} {{");
    // A drawing that was not made has no number.
    assert!(Node::build(
        "main.lua",
        &serde_json::json!({ "canvas": 1 }),
        &settings,
        &[]
    )
    .is_err());

    let dir = package("canvas", |dir| {
        fs::write(
            dir.join("screens/climate.json"),
            serde_json::json!({ "title": { "en": "A", "ru": "A" }, "body": { "canvas": 0 } })
                .to_string(),
        )
        .unwrap();
    });
    let problems = Package::load(&dir).unwrap_err();
    assert!(problems.iter().any(|p| p.path.starts_with("/body")));
    fs::remove_dir_all(dir).unwrap();
}
