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
fn separate_and_flat() {
    let layout = layout::parse(SEPARATE).unwrap();
    assert_eq!(layout.marker(),"CGS1_LAYOUT=/data/cgs1|/data/cgs1/bin|/data/cgs1/config|/data/cgs1/data|/data/cgs1/updates|");
    let paths = layout
        .0
        .into_iter()
        .collect::<std::collections::HashMap<_, _>>();
    for (key, want) in [
        ("STATION", "bin/local-air"),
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
fn reject_mixed_builds() {
    assert!(check_layout(b"legacy").is_ok());
    assert!(check_layout(format!("ELF{LAYOUT}").as_bytes()).is_ok());
    assert!(check_layout(b"ELFCGS1_LAYOUT=/data/another|").is_err());
}

#[test]
fn all_boot_templates_render() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../station/scripts");
    let mut paths = vec![dir.join("boot/boot-guard.sh"), dir.join("dev/co2-trial.sh")];
    paths.extend(
        std::fs::read_dir(dir.join("appliance"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.to_string_lossy().contains(".sh")),
    );
    for p in paths {
        let script = render(&std::fs::read_to_string(&p).unwrap());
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
