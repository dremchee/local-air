#[path = "../layout.rs"]
mod layout;
use device_paths::{check_layout, render, LAYOUT};
use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

const SEPARATE: &str = r#"[paths]
root="/data/cgs1"
bin="bin"
config="config"
data="data"
updates="updates"
"#;

#[test]
fn process_names_fit_linux_comm() {
    let names = device_paths::Programs::CURRENT;
    for (name, path) in [
        (names.service, device_paths::STATION),
        (names.display, device_paths::PANEL),
    ] {
        assert!(name.len() <= 15);
        assert!(Path::new(path).ends_with(name));
    }
}

#[test]
fn separate_and_flat() {
    let layout = layout::parse(SEPARATE).unwrap();
    assert_eq!(layout.marker(),"CGS1_LAYOUT=/data/cgs1|/data/cgs1/bin|/data/cgs1/config|/data/cgs1/data|/data/cgs1/updates|");
    let paths = layout
        .0
        .into_iter()
        .collect::<std::collections::HashMap<_, _>>();
    for (key, want) in [
        ("STATION", "bin/air-service"),
        ("PANEL", "bin/air-display"),
        ("HISTORY", "data/history.sqlite3"),
        ("DISPLAY", "config/display.json"),
        ("MQTT", "config/mqtt.json"),
        ("UPDATES", "updates"),
    ] {
        assert_eq!(paths[key], format!("/data/cgs1/{want}"));
    }
    let flat = layout::parse(
        "[paths]\nroot='/data/.local-air'\nbin='appliance'\nconfig='.'\ndata='.'\nupdates='.'",
    )
    .unwrap();
    assert_eq!(flat.marker(),"CGS1_LAYOUT=/data/.local-air|/data/.local-air/appliance|/data/.local-air|/data/.local-air|/data/.local-air|");
    let paths = flat
        .0
        .into_iter()
        .collect::<std::collections::HashMap<_, _>>();
    assert_eq!(paths["WIFI"], "/data/.local-air/wifi.json");
    assert_eq!(paths["HISTORY"], "/data/.local-air/history.sqlite3");
}

#[test]
fn reject_unsafe_layouts_before_rendering() {
    for root in [
        "/data",
        "/tmp/x",
        "/data/bin",
        "/data/etc",
        "/data/lib",
        "/data/.cgs1-ha",
        "/data/a/b",
        "/data/..",
        "/data/x y",
        "/data/$HOME",
        "/data/a;echo",
        "/data/abcdefghijklmnopqrstuvwxyz0123456789",
    ] {
        assert!(
            layout::parse(&SEPARATE.replace("/data/cgs1", root)).is_err(),
            "{root}"
        );
    }
    for (k, v) in [
        ("bin", "."),
        ("data", "bin"),
        ("config", "../etc"),
        ("updates", "boot-once"),
        ("config", "upgrade-04"),
        ("config", "upgrade-05"),
        ("data", "local-air"),
        ("bin", "a|b"),
    ] {
        assert!(
            layout::parse(&SEPARATE.replace(&format!("=\"{k}\""), &format!("=\"{v}\""))).is_err()
        );
    }
    assert!(layout::parse(&format!("{SEPARATE}other='unknown'")).is_err());
    assert!(layout::parse(&format!("{SEPARATE}[extra]\n")).is_err());
    assert!(layout::parse(&SEPARATE.replace("config=\"config\"", "")).is_err());
}

#[test]
fn flat_updates_cannot_overlap_a_configured_directory() {
    let flat = SEPARATE.replace("updates=\"updates\"", "updates=\".\"");
    for stage in [
        device_paths::PAIR_STAGE,
        device_paths::PANEL_STAGE,
        "pending-pair",
        "pending-panel",
    ] {
        let change = |config: &str| config.replace("data=\"data\"", &format!("data=\"{stage}\""));
        assert!(layout::parse(&change(&flat)).is_err(), "{stage}");
        assert!(layout::parse(&change(SEPARATE)).is_ok(), "{stage}");
    }
}

#[test]
fn reject_mixed_builds() {
    assert!(check_layout(b"legacy").is_ok());
    assert!(check_layout(format!("ELF{LAYOUT}").as_bytes()).is_ok());
    assert!(check_layout(b"ELFCGS1_LAYOUT=/data/another|").is_err());
    assert!(check_layout(format!("{LAYOUT}\0{LAYOUT}").as_bytes()).is_ok());
    for mixed in [
        format!("CGS1_LAYOUT=/data/other|\0{LAYOUT}"),
        format!("{LAYOUT}\0CGS1_LAYOUT=/data/other|"),
        format!("{LAYOUT}\0CGS1_LAYOUT="),
    ] {
        assert!(check_layout(mixed.as_bytes()).is_err());
    }
}

#[test]
fn render_handles_adjacent_repeated_paths_and_plain_shell_variables() {
    assert_eq!(
        render("$HOME @CGS_ROOT@@CGS_BIN@ @CGS_ROOT@"),
        format!(
            "$HOME {}{} {}",
            device_paths::ROOT,
            device_paths::BIN,
            device_paths::ROOT
        ),
    );
    assert!(std::panic::catch_unwind(|| render("@CGS_MISSING@")).is_err());
}

#[test]
fn all_boot_templates_render() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../station/scripts");
    let mut paths = vec![dir.join("dev/co2-trial.sh")];
    paths.extend(
        std::fs::read_dir(dir.join("appliance"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.to_string_lossy().contains(".sh")),
    );
    // The dispatcher and the watch script inherit the layout from their
    // common journal helpers, inserted by the host-side installer.
    let common = std::fs::read_to_string(dir.join("appliance/appliance-ota-common.sh")).unwrap();
    for p in paths {
        let mut source = std::fs::read_to_string(&p).unwrap();
        // The LCD prepends this helper to the restore script, which sets the paths.
        if p.ends_with("uninstall.sh") {
            source.push('\n');
            source.push_str(
                &std::fs::read_to_string(dir.join("appliance/restore-stock.sh")).unwrap(),
            );
        }
        let script = render(&source.replace("@COMMON@", &common));
        assert!(
            !script.contains("@CGS_") && script.contains(device_paths::ROOT),
            "{}",
            p.display()
        );
        let mut sh = Command::new("sh")
            .arg("-n")
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        sh.stdin
            .take()
            .unwrap()
            .write_all(script.as_bytes())
            .unwrap();
        assert!(sh.wait().unwrap().success());
    }
}
