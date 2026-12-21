//! Local station HTTP state, display check and supervisor process guard.
use super::*;
use air_display::Egui;
use air_sensors::state::StationState;

pub(super) fn get(path: &str) -> Result<Value> {
    let timeout = Duration::from_millis(150);
    let mut s = TcpStream::connect_timeout(&([127, 0, 0, 1], 18787).into(), timeout)?;
    s.set_read_timeout(Some(timeout))?;
    s.set_write_timeout(Some(timeout))?;
    write!(s, "GET /{path} HTTP/1.0\r\nHost: 127.0.0.1\r\n\r\n")?;
    let mut reply = String::new();
    s.take(65536).read_to_string(&mut reply)?;
    let (header, body) = reply.split_once("\r\n\r\n").ok_or("no HTTP header")?;
    if !header.starts_with("HTTP/1.1 200 ") {
        return Err("no live state".into());
    }
    Ok(serde_json::from_str(body)?)
}

// The local service reports its own broker status. Never use Wi-Fi
// association as proof of publication, or touch the Wi-Fi profile here.
pub(super) fn mqtt_status() -> Value {
    get("health")
        .ok()
        .filter(|v| v["simulated"] == false)
        .unwrap_or_default()
}

pub(super) fn state() -> Result<StationState> {
    let v = StationState::decode(&get("v1/state")?)?;
    if !v.direct() || v.station_cycle().is_none() {
        return Err("expected live CGS1".into());
    }
    Ok(v)
}

pub(super) fn configured_ui() -> Result<(App, Egui)> {
    let ui = Egui::new()?;
    let mut app = ui.new_app();
    app.about = air_display::about::About::device();
    app.screen.prefs = air_display::app::preferences::Preferences::from_vendor(
        &fs::read_to_string("/data/etc/setting.ini")?,
    );
    Ok((app, ui))
}

// Exercise the real loopback API and software renderer without opening DRM/input.
pub fn check_display(dir: &Path) -> Result<()> {
    let (mut app, egui) = configured_ui()?;
    app.observe_state(&state()?);
    let day = get(&app.history_path(air_display::history::Window::Day))?;
    let month = get(&app.history_path(air_display::history::Window::Month))?;
    crate::preview_history(Preview { app, egui }, dir, &day, &month)
}

pub(super) fn process(pid: &str, start: &str, name: &str, parent: Option<&str>) -> Result<String> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat"))?;
    let fields: Vec<_> = stat.split_whitespace().collect();
    if fields.get(21) != Some(&start) || fields[1] != name || parent.is_some_and(|p| fields[3] != p)
    {
        return Err("process identity changed".into());
    }
    Ok(fields[2].into())
}

pub(super) fn guard(ids: &[String]) -> Result<()> {
    let [wd, wt, app, at, worker, start] = ids else {
        return Err("expected trial process identities".into());
    };
    if process(wd, wt, "(watchdog.sh)", Some("1"))? != "T"
        || process(app, at, "(SnowApp)", Some(wd))? != "Z"
        || process(worker, start, "(air-service)", None)? == "Z"
        || fs::read_link(format!("/proc/{worker}/exe"))?
            != std::env::current_dir()?.join("air-service")
    {
        return Err("no exclusive handoff".into());
    }
    Ok(())
}
