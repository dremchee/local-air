use super::*;
use history::CHANNELS;
use rusqlite::Connection;
const ID: &str = "00000000-0000-4000-8000-000000000002";
const SLOT: i64 = 1_800_000_000_000;
const VALUES: [Option<f64>; 5] = [Some(890.), Some(23.2), Some(34.), None, None];

#[test]
fn legacy_recording_if_available() -> Result<()> {
    let out = Path::new(STATION).join("recordings/boot-cor3t444");
    if out.is_dir() {
        evidence::verify(&out)?;
    }
    Ok(())
}
fn fixture(out: &Path, panel: bool) -> Result<()> {
    let put = |k: &str, s: &str| fs::write(out.join(k), s);
    put("original", "#!/bin/sh\n# Dummy launcher\n")?;
    let launcher = sha(out.join("original"))?;
    put("previous", "00000000-0000-4000-8000-000000000001\n")?;
    let display = if panel {
        format!("{}  air-display\n", "1".repeat(64))
    } else {
        String::new()
    };
    put("manifest", &format!("{launcher}  original\n{display}"))?;
    let release = if panel {
        "130.29 panel_released=233 result=0 samples=58\n"
    } else {
        ""
    };
    put("guard.log",&format!("8.97 restored=yes boot_id={ID} rtc=1799999940\n9.04 before_station snowapp=absent watchdog=absent\n130.30 released=232 result=0 reason=exit\n{release}"))?;
    put(
        "timeline.txt",
        &format!(
            "{ID}\n142.67 511.82\n{launcher}  {START}\nstation= app=300 watchdog=299 node=301\n"
        ),
    )?;
    let mut log = create(out.join("station.log"))?;
    for n in 1..=60 {
        let at = SLOT - 60_000 + (n - 1) * 2_000;
        writeln!(log,"heartbeat {n}\ncycle={n} at={at} values=[Some(890.0), Some(23.2), Some(34.0), None] tvoc_raw=Some(590.0) errors=[0, 0, 0]")?;
        if [5, 23, 58].contains(&n) {
            let mut sensors = json!({});
            for (key, v) in CHANNELS.into_iter().zip(VALUES) {
                let enabled = key != "pm25";
                let status = if !enabled {
                    "disabled"
                } else if v.is_none() {
                    "preparing"
                } else {
                    "collecting"
                };
                sensors[key] = json!({"status":status,"powered":enabled,"polls":if enabled{n}else{0},"value":v,"sampled_ms":v.map(|_|at)});
            }
            save(
                &out.join(format!("{n:02}-state.json")),
                &json!({"simulated":false,"source":"direct","sensors":sensors}),
            )?;
            let mut h = json!({"simulated":false,"mqtt":null,"polls":n,"status":"ok"});
            if panel {
                h["mqtt_source"] = json!("unavailable")
            }
            save(&out.join(format!("{n:02}-health.json")), &h)?;
        }
    }
    writeln!(log, "cycles=60 valid=[60, 60, 60, 0]")?;
    for name in ["before", "after"] {
        let db = Connection::open(out.join(format!("{name}.sqlite3")))?;
        let prior = SLOT - 900_000;
        db.execute_batch(&format!(
            "CREATE TABLE readings(slot_ms,is_quarter,observed_ms,co2,temperature,humidity,tvoc);
     CREATE TABLE particles(slot_ms,is_quarter,observed_ms,value);
     INSERT INTO readings VALUES({prior},1,{prior},890,23.2,34,null);
     INSERT INTO particles VALUES({prior},1,{prior},12);"
        ))?;
        if name == "after" {
            db.execute_batch(&format!("INSERT INTO readings VALUES({SLOT},1,{SLOT},890,23.2,34,null),({SLOT},0,{SLOT}+58000,890,23.2,34,null);"))?
        }
    }
    if panel {
        put("panel.log","panel_heartbeat 5\npanel_heartbeat 23\npanel_heartbeat 58\nend reason=station_exit frames=180\n")?;
        save(
            &out.join("recovery.json"),
            &json!({"boot_id":ID,"uptime":"142.67","launcher":launcher,"app":"300","watchdog":"299","station":"","panel":"","lock":"300","disarmed":"yes","pm_disabled":"yes","uart":"yes","touch":"yes"}),
        )?;
        for (name, n, step, offset) in
            [("24h", 96, 900_000, 0), ("30d", 30, 86_400_000, 10_800_000)]
        {
            let end = (SLOT + offset) / step * step - offset;
            let mut sensors = json!({});
            for (key, value) in CHANNELS.into_iter().zip(VALUES) {
                let mut series = vec![Value::Null; n];
                let point = if key == "pm25" { Some(12.) } else { value };
                if n == 96 {
                    series[94] = json!(point);
                    series[95] = json!(value)
                } else if let Some(x) = point {
                    series[29] = json!({"min":x,"max":x})
                }
                sensors[key] = json!(series);
            }
            save(
                &out.join(format!("history-{name}.json")),
                &json!({"window":name,"simulated":false,"now_ms":SLOT+30_000,"step_ms":step,"end_ms":end,"start_ms":end-step*(n as i64-1),"sensors":sensors}),
            )?;
        }
    }
    Ok(())
}

#[test]
fn station_only() -> Result<()> {
    let d = tempfile::tempdir()?;
    fixture(d.path(), false)?;
    evidence::verify(d.path())?;
    fs::remove_file(d.path().join("05-state.json"))?;
    assert!(evidence::verify(d.path()).is_err());
    Ok(())
}
#[test]
fn panel_and_rejected_evidence() -> Result<()> {
    let d = tempfile::tempdir()?;
    let out = d.path();
    fixture(out, true)?;
    evidence::verify(out)?;
    for (file, old, new, expected) in [
        ("history-24h.json", "890.0", "800.0", "24h history mismatch"),
        (
            "history-30d.json",
            "\"min\":890.0",
            "\"min\":100.0",
            "30d history mismatch",
        ),
        (
            "manifest",
            "1111111111",
            "invalid",
            "invalid air-display entry",
        ),
        (
            "panel.log",
            "heartbeat 23",
            "heartbeat 5",
            "poll count did not increase",
        ),
        (
            "panel.log",
            "heartbeat 23",
            "heartbeat 3",
            "poll count did not increase",
        ),
        (
            "panel.log",
            "heartbeat 58",
            "heartbeat 61",
            "poll count exceeds",
        ),
        (
            "panel.log",
            "end reason=",
            "stopped reason=",
            "clean shutdown is missing",
        ),
        (
            "guard.log",
            "panel_released=233 result=0",
            "panel_released=233 result=1",
            "panel did not exit successfully",
        ),
        (
            "guard.log",
            "released=232 result=0",
            "released=232 result=1",
            "station did not exit successfully",
        ),
        (
            "recovery.json",
            "\"panel\":\"\"",
            "\"panel\":\"233\"",
            "air-display is still running",
        ),
        (
            "recovery.json",
            "\"station\":\"\"",
            "\"station\":\"232\"",
            "local-air is still running",
        ),
        ("recovery.json", "142.67", "134.9", "captured too soon"),
        (
            "recovery.json",
            "\"lock\":\"300\"",
            "\"lock\":\"232\"",
            "did not regain the UART",
        ),
        (
            "recovery.json",
            "\"app\":\"300\"",
            "\"app\":\"\"",
            "watchdog did not return",
        ),
        (
            "05-health.json",
            "\"mqtt\":null",
            "\"mqtt\":{}",
            "MQTT was not disabled",
        ),
        (
            "05-health.json",
            "unavailable",
            "profile",
            "MQTT was not disabled",
        ),
        (
            "05-state.json",
            "disabled",
            "collecting",
            "PM2.5 was active",
        ),
        (
            "station.log",
            "errors=[0, 0, 0]",
            "clock_trusted=false",
            "untrusted station clock",
        ),
        (
            "station.log",
            "cycles=60 valid=",
            "cycles=59 valid=",
            "station summary does not match",
        ),
    ] {
        let path = out.join(file);
        let original = fs::read_to_string(&path)?;
        assert!(original.contains(old), "{file} {old}");
        fs::write(&path, original.replacen(old, new, 1))?;
        let e = evidence::verify(out).unwrap_err();
        assert!(e.to_string().contains(expected), "{file} {e}");
        fs::write(path, original)?;
    }
    Connection::open(out.join("after.sqlite3"))?
        .execute("INSERT INTO particles VALUES(?1,0,?1+58000,15)", [SLOT])?;
    assert!(evidence::verify(out)
        .unwrap_err()
        .to_string()
        .contains("unexpected new PM2.5 rows"));
    Ok(())
}
