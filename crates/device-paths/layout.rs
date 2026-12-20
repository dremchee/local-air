//! Compile-time layout shared by host tools, boot templates and ARM binaries.
use serde::Deserialize;
#[path = "src/stages.rs"]
mod stages;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    paths: Paths,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Paths {
    root: String,
    bin: String,
    config: String,
    data: String,
    updates: String,
}

pub struct Layout(pub Vec<(&'static str, String)>);
impl Layout {
    pub fn marker(&self) -> String {
        let mut marker = String::from("CGS1_LAYOUT=");
        for (_, path) in &self.0[..5] {
            marker.push_str(path);
            marker.push('|');
        }
        marker
    }
}

// These names become unquoted shell words in privileged startup scripts.
fn valid(name: &str) -> bool {
    name.len() <= 32
        && name
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

pub fn parse(source: &str) -> Result<Layout, String> {
    let Paths {
        root,
        bin,
        config,
        data,
        updates,
    } = toml::from_str::<Config>(source)
        .map_err(|e| e.to_string())?
        .paths;
    let name = root.strip_prefix("/data/").unwrap_or("");
    if !valid(name.strip_prefix('.').unwrap_or(name))
        || matches!(name, "bin" | "etc" | ".cgs1-ha" | "lost+found" | "lib")
    {
        return Err("expected a dedicated /data/<name> directory".into());
    }
    let mut occupied: std::collections::HashSet<String> = [
        "local-air",
        "air-service",
        "air-display",
        "boot-once",
        "upgrade-03",
        "upgrade-04",
        "upgrade-05",
        "panels",
    ]
    .map(String::from)
    .into();
    // With flat updates the switch directories are siblings of bin/config/data.
    if updates == "." {
        occupied.extend(
            [
                stages::PANEL_STAGE,
                stages::PAIR_STAGE,
                "pending-panel",
                "pending-pair",
            ]
            .map(String::from),
        );
    }
    let mut directory = |key: &str, value: &str| -> Result<String, String> {
        if value == "." && key != "bin" {
            return Ok(root.clone());
        }
        if !valid(value) || !occupied.insert(value.into()) {
            return Err(format!("unsafe or duplicate paths.{key}"));
        }
        Ok(format!("{root}/{value}"))
    };
    let bin = directory("bin", &bin)?;
    let config = directory("config", &config)?;
    let data = directory("data", &data)?;
    let updates = directory("updates", &updates)?;
    Ok(Layout(vec![
        ("ROOT", root.clone()),
        ("BIN", bin.clone()),
        ("CONFIG", config.clone()),
        ("DATA", data.clone()),
        ("UPDATES", updates.clone()),
        ("HISTORY", format!("{data}/history.sqlite3")),
        ("DISPLAY", format!("{config}/display.json")),
        ("WIFI", format!("{config}/wifi.json")),
        ("MQTT", format!("{config}/mqtt.json")),
        ("STATION", format!("{bin}/air-service")),
        ("PANEL", format!("{bin}/air-display")),
        ("LOCK", format!("{root}/supervisor.lock")),
        ("BOOT", format!("{root}/boot-once")),
    ]))
}
