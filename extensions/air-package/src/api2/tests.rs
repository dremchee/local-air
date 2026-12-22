use super::*;
use serde_json::{json, Value};
use std::{fs, path::PathBuf};

const HOST: [Capability; 3] = [Capability::Lua, Capability::Ui, Capability::HistoryOpen];

fn gauge() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/api2/gauge")
}

fn parse(change: impl FnOnce(&mut Value)) -> Vec<(&'static str, String)> {
    let mut value = serde_json::from_slice(&fs::read(gauge().join(FILE)).unwrap()).unwrap();
    change(&mut value);
    let mut problems = Vec::new();
    Manifest::parse(&value, &HOST, &mut problems);
    problems.into_iter().map(|p| (p.code, p.path)).collect()
}

#[test]
fn each_api_reads_only_its_own_packages() {
    let manifest = Manifest::load(&gauge(), &HOST).unwrap();
    assert_eq!(manifest.id, "home.gauge");
    assert_eq!(manifest.requires, HOST);
    assert_eq!(
        manifest.permissions,
        Permissions {
            sensors: vec![Sensor::Co2, Sensor::Temperature],
            actions: vec![Action::OpenHistory],
        }
    );
    // The panel and the SDK load packages through API 1 alone.
    let refused = crate::Package::load(&gauge()).unwrap_err();
    assert_eq!(refused.len(), 1);
    assert_eq!(refused[0].code, "unsupported_api");
    let rooms = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../sdk/examples/rooms");
    let refused = Manifest::load(&rooms, &HOST).unwrap_err();
    assert_eq!(refused.len(), 1);
    assert_eq!(refused[0].code, "unsupported_api");
}

#[test]
fn unmet_requirements_fail_before_activation() {
    let at = |code, path: &str| vec![(code, path.to_owned())];
    assert!(parse(|_| {}).is_empty());
    let cases: [(&str, Value, _); 9] = [
        ("/api", json!(3), at("unsupported_api", "/api")),
        (
            "/requires/1",
            json!("teleport"),
            at("unknown_capability", "/requires/1"),
        ),
        (
            "/requires/1",
            json!("canvas"),
            at("unsupported_capability", "/requires/1"),
        ),
        ("/requires/0", json!("ui"), {
            let mut both = at("duplicate", "/requires/1");
            both.extend(at("missing_capability", "/requires"));
            both
        }),
        (
            "/requires",
            json!(["lua"]),
            at("missing_capability", "/permissions/actions/0"),
        ),
        (
            "/permissions/sensors/0",
            json!("radon"),
            at("bad_value", "/permissions/sensors/0"),
        ),
        (
            "/permissions/actions/0",
            json!("shell"),
            at("bad_value", "/permissions/actions/0"),
        ),
        ("/entry", json!("main.luac"), at("bad_path", "/entry")),
        ("/id", json!("gauge"), at("bad_id", "/id")),
    ];
    for (path, value, expected) in cases {
        let found = parse(|m| *m.pointer_mut(path).unwrap() = value.clone());
        assert_eq!(found, expected, "{path} {value}");
    }
    for field in ["requires", "permissions", "entry", "api"] {
        let found = parse(|m| drop(m.as_object_mut().unwrap().remove(field)));
        assert_eq!(found, at("missing_field", &format!("/{field}")));
    }
    assert_eq!(
        parse(|m| m["screens"] = json!([])),
        at("unknown_field", "/screens")
    );
}

#[test]
fn the_entry_is_source_text_inside_the_package() {
    let dir = std::env::temp_dir().join(format!("air-package-entry-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir(&dir).unwrap();
    fs::copy(gauge().join(FILE), dir.join(FILE)).unwrap();
    let code = || Manifest::load(&dir, &HOST).map_err(|p| p[0].code);
    assert_eq!(code().unwrap_err(), "missing_file");
    fs::write(dir.join("main.lua"), b"\x1bLua\0").unwrap();
    assert_eq!(code().unwrap_err(), "bad_source");
    fs::write(dir.join("main.lua"), b"-- \xff").unwrap();
    assert_eq!(code().unwrap_err(), "bad_source");
    fs::write(dir.join("main.lua"), vec![b' '; MAX_ENTRY as usize + 1]).unwrap();
    assert_eq!(code().unwrap_err(), "too_large");
    fs::write(dir.join("main.lua"), "-- ok").unwrap();
    assert!(code().is_ok());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_host_acts_only_on_declared_granted_and_current_requests() {
    let manifest = Manifest::load(&gauge(), &HOST).unwrap();
    let read = Request::Read;
    let history = |sensor| Request::OpenHistory {
        sensor,
        period: Period::Day,
    };
    let mut instance = Instance::new(&manifest, manifest.permissions.clone(), 1);
    let batch = [read(Sensor::Co2), history(Sensor::Co2)];
    assert_eq!(instance.check(1, &batch), Ok(()));
    // One bad request refuses the whole batch.
    for bad in [read(Sensor::Pm25), history(Sensor::Humidity)] {
        assert_eq!(
            instance.check(1, &[batch[0], bad]),
            Err(Refusal::Undeclared)
        );
    }

    // The owner withdraws the action and one sensor.
    let granted = Permissions {
        sensors: vec![Sensor::Co2, Sensor::Pm25],
        actions: vec![],
    };
    instance.grant(granted, 2);
    assert_eq!(instance.check(1, &batch), Err(Refusal::Stale));
    assert_eq!(instance.check(2, &batch), Err(Refusal::Denied));
    assert_eq!(
        instance.check(2, &[read(Sensor::Temperature)]),
        Err(Refusal::Denied)
    );
    assert_eq!(instance.check(2, &batch[..1]), Ok(()));
    // A grant cannot add what the manifest never asked for.
    assert_eq!(
        instance.check(2, &[read(Sensor::Pm25)]),
        Err(Refusal::Undeclared)
    );

    instance.cancel();
    assert_eq!(instance.check(2, &batch[..1]), Err(Refusal::Canceled));
    assert_eq!(instance.check(2, &[]), Err(Refusal::Canceled));
}
