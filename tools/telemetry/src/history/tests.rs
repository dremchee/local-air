use super::*;
use rusqlite::Connection;
use std::os::unix::fs::PermissionsExt;
const MID: i64 = 20000 * DAY - OFFSET;
fn rows() -> Vec<Point> {
    [
        (MID - STEP, 500., 20., 45., Some(20.), None),
        (MID, 600., 21., 40., None, Some(0.)),
        (MID + STEP * 2, 400., 25., 37., Some(14.), Some(7.)),
    ]
    .map(|(slot, a, b, c, d, e)| Point {
        slot,
        observed: slot - 3,
        values: [Some(a), Some(b), Some(c), d, e],
    })
    .to_vec()
}
#[test]
fn quarter_and_rtc_limits() -> Result<()> {
    let r = rows();
    let q = MID + 2 * STEP;
    for now in [q + 6100, q + STEP + 6000] {
        assert_eq!(archive::current_quarter(&r, now)?, q)
    }
    for now in [q + STEP + 6001, q + 2 * STEP, q - STEP] {
        assert!(archive::current_quarter(&r, now).is_err())
    }
    assert!(archive::current_quarter(&[], q).is_err());
    for n in 99..=102 {
        assert_eq!(rtc(&format!("100\nrk816\n{n}\n101"))?, n)
    }
    for raw in [
        "100\nrk816\n103\n101",
        "100\nrk816\n100\n99",
        "100\nrk816\n101\n102",
        "100\nother\n100\n100",
        "100\nrk816\n100",
        "100\nrk816\n?\n100",
    ] {
        assert!(rtc(raw).is_err())
    }
    Ok(())
}

#[test]
fn freshness_and_identifier() -> Result<()> {
    let db = Connection::open_in_memory()?;
    let check = |r: &[Point], now: i64, trusted: bool| {
        archive::check_times(
            &db,
            r,
            MID,
            MID,
            &[&json!({"now_ms":now,"clock_trusted":trusted})],
        )
    };
    assert!(check(&[], MID, true).is_err());
    db.pragma_update(None, "application_id", i32::from_be_bytes(*b"LAH1"))?;
    assert_eq!(check(&[], MID, true)?, None);
    for (slot, age) in [
        (MID, 6000),
        (MID, -1),
        (MID, 6001),
        (MID + STEP, 0),
        (MID - 1, 0),
    ] {
        let p = Point {
            slot,
            observed: slot - age,
            values: [None; 5],
        };
        let got = check(&[p], MID - 6000, true);
        if age == 6000 {
            assert_eq!(got?, Some(6000))
        } else {
            assert!(got.is_err())
        }
    }
    for (now, trusted) in [(MID - 6001, true), (MID + 1000, true), (MID, false)] {
        assert!(check(&[], now, trusted).is_err())
    }
    Ok(())
}
#[test]
fn last_slot_accepts_checkpoint_and_rejects_invalid_maximum() -> Result<()> {
    let db = Connection::open_in_memory()?;
    db.execute_batch("CREATE TABLE readings(slot_ms,is_quarter,observed_ms)")?;
    assert_eq!(archive::last_slot(&db, MID)?, None);
    // Collector checkpoint (is_quarter=0) after the latest quarter is the maximum.
    db.execute_batch(&format!(
        "INSERT INTO readings VALUES({MID}-{STEP},1,{MID}-{STEP}-3),({MID},0,{MID}+200)"
    ))?;
    assert_eq!(archive::last_slot(&db, MID + 200)?, Some(MID));
    assert_eq!(archive::last_slot(&db, MID - 999)?, Some(MID));
    assert!(archive::last_slot(&db, MID - 1000).is_err());
    for bad in [MID + STEP, MID + 1, -STEP] {
        db.execute("DELETE FROM readings", [])?;
        db.execute("INSERT INTO readings VALUES(?1,0,?1)", [bad])?;
        assert!(archive::last_slot(&db, MID + 5000).is_err(), "{bad}");
    }
    Ok(())
}
#[test]
fn immutable_copy_matches_pm_and_corrections_by_observation() -> Result<()> {
    let d = tempfile::tempdir()?;
    let path = d.path().join("with #?%.sqlite3");
    let r = rows();
    {
        let db = Connection::open(&path)?;
        db.execute_batch(
            "CREATE TABLE readings(slot_ms,is_quarter,observed_ms,co2,temperature,humidity,tvoc);
    CREATE TABLE particles(slot_ms,is_quarter,observed_ms,value);
    CREATE TABLE display_changes(slot_ms,observed_ms,co2,temperature,humidity,tvoc,pm25);",
        )?;
        for p in &r {
            let [a, b, c, d, e] = p.values;
            db.execute(
                "INSERT INTO readings VALUES(?1,1,?2,?3,?4,?5,?6)",
                (p.slot, p.observed, a, b, c, d),
            )?;
            db.execute(
                "INSERT INTO particles VALUES(?1,1,?2,?3)",
                (
                    p.slot,
                    p.observed - if e.is_none() { 1 } else { 0 },
                    e.unwrap_or(99.),
                ),
            )?;
        }
        db.execute_batch(&format!(
            "INSERT INTO readings VALUES({MID},0,{MID},666,21,40,0);
    INSERT INTO display_changes VALUES({MID}-{STEP},{MID}-{STEP}-4,200,21,33,99,33),
    ({MID},{MID}-3,350,null,null,99,7),({MID}+2*{STEP},{MID}+2*{STEP}-3,810,null,null,0,null);"
        ))?;
    }
    let db = archive::open(&path)?;
    assert!(db.execute("DELETE FROM readings", []).is_err());
    assert_eq!(archive::points(&db, false)?, r);
    let corrected = archive::points(&db, true)?;
    assert_eq!(corrected[0], r[0]);
    assert_eq!(
        corrected[1].values,
        [Some(350.), Some(21.), Some(40.), None, Some(7.)]
    );
    assert_eq!(
        corrected[2].values,
        [Some(810.), Some(25.), Some(37.), Some(0.), Some(7.)]
    );
    assert_eq!(
        receipt::display_changes(&r, &corrected)?,
        json!([corrected[1].row(), corrected[2].row()])
    );
    assert_eq!(receipt::display_changes(&r, &r)?, json!([]));
    assert!(receipt::display_changes(&r, &corrected[1..]).is_err());
    let mut wrong_cycle = corrected.clone();
    wrong_cycle[0].observed -= 1;
    assert!(receipt::display_changes(&r, &wrong_cycle).is_err());
    let mut f = daily();
    f.display = true;
    f.data["offsets_applied"] = json!(true);
    for (k, a, b) in [("co2", 350, 810), ("tvoc", 0, 0), ("pm25", 7, 7)] {
        f.data["sensors"][k][29] = json!({"min":a,"max":b})
    }
    f.compare(&r, &corrected, false)?;
    assert!(f.compare(&r, &r, false).is_err());
    f.display = false;
    assert!(f.compare(&r, &corrected, false).is_err());
    f.data.as_object_mut().unwrap().remove("offsets_applied");
    f.display = true;
    assert!(f.compare(&r, &corrected, false).is_err());
    Ok(())
}
#[test]
fn private_iso_and_exclusive_creation() -> Result<()> {
    let d = tempfile::tempdir()?;
    let dest = d.path().join("export.json");
    let slot = 1_772_946_000_000;
    let p = Point {
        slot,
        observed: slot - 1,
        values: [Some(500.), Some(20.25), Some(45.), None, Some(0.)],
    };
    archive::export(&dest, &[p])?;
    assert_eq!(archive::iso(0)?, "1970-01-01T00:00:00.000Z");
    assert_eq!(fs::metadata(&dest)?.permissions().mode() & 0o777, 0o600);
    assert!(archive::export(&dest, &[]).is_err());
    let v = read_json(dest)?;
    assert_eq!(v["points"][0]["slot_utc"], "2026-03-08T05:00:00.000Z");
    assert_eq!(v["points"][0]["observed_utc"], "2026-03-08T04:59:59.999Z");
    assert_eq!(v["points"][0]["tvoc"], Value::Null);
    assert_eq!(v["points"][0]["pm25"], 0.);
    assert_eq!(v["units"]["pm25"], "μg/m³");
    Ok(())
}
#[test]
fn heat_and_baseline() {
    let now = MID / 1000;
    let heat = json!({"basic":-10,"wifi":10,"brightness":0,"cpu_load":0,"battery":0,"charging":0,"warm_start":0,"warm_target":0.25});
    for h in [true, false] {
        assert_eq!(archive::status(None, MID, h)["status"], "missing");
        let limit = if h { 1800 } else { 604800 };
        for (age, status) in [(limit - 1, "valid"), (limit, "expired"), (-1, "future")] {
            let v = if h {
                json!([now - age, heat])
            } else {
                json!({"value":"ab12CD34","saved_s":now-age})
            };
            let result = archive::status(Some(&v.to_string()), MID, h);
            assert_eq!(
                result,
                json!({"status":status,"saved_s":now-age,"age_s":age})
            );
        }
    }
    for k in ["abcdxyz1", "FFFFFFFF", "00000000"] {
        assert_eq!(
            archive::status(
                Some(&json!({"value":k,"saved_s":now}).to_string()),
                MID,
                false
            )["status"],
            "malformed"
        )
    }
    for (k, v) in [
        ("charging", json!(true)),
        ("warm_target", json!(10.01)),
        ("wifi", Value::Null),
    ] {
        let mut broken = heat.clone();
        broken[k] = v;
        assert_eq!(
            archive::status(Some(&json!([now, broken]).to_string()), MID, true)["status"],
            "malformed"
        )
    }
    for v in [
        json!([now, {}]),
        json!([now, heat, null]),
        json!([now as f64, heat]),
        Value::Null,
    ] {
        assert_eq!(
            archive::status(Some(&v.to_string()), MID, true)["status"],
            "malformed"
        )
    }
}

fn feed(window: Window, now: i64, end: i64) -> Feed {
    let (n, step) = if matches!(window, Window::Hours) {
        (96, STEP)
    } else {
        (30, DAY)
    };
    let mut data = json!({"now_ms":now,"start_ms":end-(n-1)*step,"step_ms":step,"end_ms":end,"window":window.name(),"simulated":false});
    for k in CHANNELS.into_iter().chain(["poa", "pmv"]) {
        data[if CHANNELS.contains(&k) {
            "sensors"
        } else {
            "indices"
        }][k] = json!(vec![Value::Null; n as usize])
    }
    Feed {
        window,
        data,
        indexed: true,
        display: false,
    }
}
fn daily() -> Feed {
    let mut f = feed(Window::Days, MID + 2 * STEP + 1, MID);
    for (k, (prev, min, max)) in CHANNELS.into_iter().chain(["poa", "pmv"]).zip([
        (Some(500), 400, 600),
        (Some(20), 21, 25),
        (Some(45), 37, 40),
        (Some(20), 14, 14),
        (None, 0, 7),
        (Some(90), 88, 92),
        (Some(-1), 0, 1),
    ]) {
        let series = &mut f.data[if CHANNELS.contains(&k) {
            "sensors"
        } else {
            "indices"
        }][k];
        if let Some(p) = prev {
            series[28] = json!({"min":p,"max":p})
        }
        series[29] = json!({"min":min,"max":max});
    }
    f
}
#[test]
fn daily_extremes_and_hourly_gaps() -> Result<()> {
    let r = rows();
    let mut f = daily();
    f.compare(&r, &[], false)?;
    f.data["indices"]["pmv"][29]["min"] = json!(false);
    assert!(f.compare(&r, &[], false).is_err());
    let mut f = feed(Window::Hours, MID + 2 * STEP + 1, MID + 2 * STEP);
    for (i, p) in r.iter().enumerate() {
        let at = [92, 93, 95][i];
        for (k, v) in CHANNELS.into_iter().zip(p.values) {
            f.data["sensors"][k][at] = json!(v)
        }
        f.data["indices"]["poa"][at] = json!([90, 88, 92][i]);
        f.data["indices"]["pmv"][at] = json!([-1, 0, 1][i]);
    }
    f.compare(&r, &[], false)?;
    for bad in [json!(true), json!(1.), json!(-1), Value::Null] {
        f.data["indices"]["pmv"][95] = bad;
        assert!(f.compare(&r, &[], false).is_err())
    }
    f.data["indices"].as_object_mut().unwrap().remove("poa");
    assert!(f.compare(&r, &[], false).is_err());
    f.data.as_object_mut().unwrap().remove("indices");
    f.indexed = false;
    f.compare(&r, &[], false)?;
    f.data["sensors"]["tvoc"][93] = json!(0);
    assert!(f.compare(&r, &[], false).is_err());
    Ok(())
}

#[test]
fn shifted_day_edges() -> Result<()> {
    for offset in [-28800, 20700] {
        let midnight = MID + OFFSET - offset * 1000;
        for (now, end) in [(midnight - 1, midnight - DAY), (midnight, midnight)] {
            let mut f = feed(Window::Shift(offset), now, end);
            f.data["day_offset_s"] = json!(offset);
            let first = end - 29 * DAY;
            let mut r = vec![];
            for (i, slot) in [
                first - STEP,
                first,
                first + STEP,
                end - STEP,
                end,
                end + STEP,
            ]
            .into_iter()
            .enumerate()
            {
                r.push(Point {
                    slot,
                    observed: slot,
                    values: [None, None, None, None, Some(i as f64)],
                })
            }
            let series = &mut f.data["sensors"]["pm25"];
            series[0] = json!({"min":1,"max":2});
            series[28] = json!({"min":3,"max":3});
            series[29] = json!({"min":4,"max":if now<midnight{5}else{4}});
            f.compare(&r, &[], false)?;
            for bad in [json!(offset as f64), Value::Null, json!(-offset)] {
                f.data["day_offset_s"] = bad;
                assert!(f.compare(&r, &[], false).is_err())
            }
        }
    }
    Ok(())
}
#[test]
fn dst_calendar() -> Result<()> {
    for (ymd, hours) in [("2026-03-09T04:00:00Z", 23), ("2026-11-02T05:00:00Z", 25)] {
        let end = ymd.parse::<jiff::Timestamp>()?.as_millisecond();
        let starts = feeds::calendar(end)?;
        assert_eq!(starts[29] * 1000, end);
        assert_eq!(starts[29] - starts[28], 3600 * hours);
        assert_eq!(feeds::calendar(end - 1)?[1..], starts[..30]);
        let mut f = feed(Window::Calendar(starts.clone()), end, end);
        f.data["start_ms"] = json!(starts[0] * 1000);
        f.data["step_ms"] = Value::Null;
        f.data["day_starts_s"] = json!(starts);
        let r = [starts[28] * 1000, end - STEP, end, end + STEP]
            .into_iter()
            .enumerate()
            .map(|(i, slot)| Point {
                slot,
                observed: slot,
                values: [None, None, None, None, Some(i as f64)],
            })
            .collect::<Vec<_>>();
        f.data["sensors"]["pm25"][28] = json!({"min":0,"max":1});
        f.data["sensors"]["pm25"][29] = json!({"min":2,"max":2});
        f.compare(&r, &[], false)?;
        for (k, bad) in [
            ("day_starts_s", json!(&starts[..30])),
            ("day_offset_s", Value::Null),
            ("step_ms", json!(DAY)),
            ("start_ms", json!((starts[0] * 1000) as f64)),
            ("end_ms", json!(starts[30] * 1000)),
        ] {
            let old = f.data.clone();
            f.data[k] = bad;
            assert!(f.compare(&r, &[], false).is_err());
            f.data = old;
        }
    }
    Ok(())
}

#[test]
fn live_sensors_pm_warmup_and_freshness() -> Result<()> {
    let mut state = json!({});
    for (k, v) in CHANNELS.into_iter().zip(rows()[0].values) {
        state["sensors"][k] = json!({"powered":true,"status":"collecting","value":v,"raw":v,"sampled_ms":MID,"stale_after_ms":6000,"age_ms":200});
    }
    state["sensors"]["pm25"] = json!({"powered":false,"status":"disabled","value":null,"raw":null});
    state["sensors"]["tvoc"] =
        json!({"status":"preparing","value":null,"raw":null,"remaining_ms":1000});
    receipt::sensors(&state, false)?;
    assert!(receipt::sensors(&state, true).is_err());
    // A night pause of an enabled sensor reads like a disabled one.
    state["sensors"]["pm25"]["pm25_paused"] = json!(true);
    receipt::sensors(&state, true)?;
    assert!(receipt::sensors(&state, false).is_err());
    state["sensors"]["pm25"] = json!({"powered":true,"status":"collecting","value":0});
    receipt::sensors(&state, true)?;
    assert!(receipt::sensors(&state, false).is_err());
    state["sensors"]["tvoc"]["raw"] = json!(0);
    assert!(receipt::sensors(&state, true).is_err());
    assert_eq!(feeds::current(&state), [Some(500.), Some(20.), Some(45.)]);
    state["sensors"]["humidity"]["sampled_ms"] = json!(MID - 1);
    assert_eq!(feeds::derive(&feeds::current(&state)), [Some(90), None]);
    state["sensors"]["co2"]["age_ms"] = json!(6000);
    assert_eq!(feeds::current(&state)[0], None);
    Ok(())
}
#[test]
fn receipt_must_match_configured_upgrade_destination() -> Result<()> {
    let stage = upgrade::destination();
    for path in [&stage, &upgrade::previous_destination()] {
        let prior = json!({"version":2,"destination":path});
        assert!(
            matches!(receipt::Mode::from_prior(&prior)?, receipt::Mode::Upgrade(dir) if &dir == path)
        );
    }
    assert!(receipt::destination(&json!({"version":1}))
        .unwrap_err()
        .to_string()
        .contains("upgrade-03"));
    for prior in [
        json!({"version":2}),
        json!({"version":2,"destination":format!("{stage}/previous")}),
        json!({"version":3,"destination":stage}),
    ] {
        assert!(receipt::destination(&prior).is_err());
    }
    Ok(())
}
#[test]
fn upgrade_uses_new_boot_and_retained_release() -> Result<()> {
    let prior = json!({"boot":"a","source":["old","launcher1"],"target":["new","launcher2"]});
    let (old, new) = (&prior["source"], &prior["target"]);
    receipt::verify_transition(&prior, "b", new, old, "base")?;
    for (id, active, retained, panel) in [
        ("a", new, old, "base"),
        ("b", old, old, "base"),
        ("b", new, new, "base"),
        ("b", new, old, "trial"),
    ] {
        assert!(receipt::verify_transition(&prior, id, active, retained, panel).is_err())
    }
    Ok(())
}
#[test]
fn upgrade_profiles_are_saved_and_required_equal_in_v4_only() -> Result<()> {
    use receipt::{parse_profiles, upgrade_snapshot, Mode};
    let first = "00000000-0000-4000-8000-000000000001";
    let next = "00000000-0000-4000-8000-000000000002";
    let hash = "a".repeat(64);
    let profiles = parse_profiles(&format!("{hash}  display.json\n{hash}  mqtt.json"))?;
    let stage = upgrade::destination();
    let (old, new) = (
        json!(["b".repeat(64), "c".repeat(64)]),
        json!(["d".repeat(64), "e".repeat(64)]),
    );

    // New receipt saves profiles under v4, and the saved receipt is a valid upgrade prior.
    let v4 = upgrade_snapshot(&stage, &new, first, &old, None, || Ok(profiles.clone()))?;
    assert_eq!(v4["version"], 4);
    assert_eq!(v4["profiles"], profiles);
    assert!(matches!(Mode::from_prior(&v4)?, Mode::Upgrade(dir) if dir == stage));

    // Startup/after: equal profiles carry forward; any difference, same boot or read failure fails.
    let check =
        |boot, settings| upgrade_snapshot(&stage, &new, boot, &new, Some(&v4), || Ok(settings));
    assert_eq!(check(next, profiles.clone())?["profiles"], profiles);
    let mut changed = profiles.clone();
    changed["mqtt.json"] = json!("b".repeat(64));
    let mut added = profiles.clone();
    added["weather.json"] = json!(hash);
    let dropped = parse_profiles(&format!("{hash}  display.json"))?;
    for other in [changed, added, dropped] {
        assert!(check(next, other).is_err());
    }
    assert!(check(first, profiles.clone()).is_err());
    assert!(upgrade_snapshot(&stage, &new, next, &new, Some(&v4), || bail!("device")).is_err());

    // Legacy v2 without profiles still works and never reads the device.
    let v2 = json!({"version":2,"destination":stage,"boot":first});
    let after = upgrade_snapshot(&stage, &new, next, &new, Some(&v2), || {
        panic!("profile read")
    })?;
    assert_eq!(after["version"], 2);
    assert!(after.get("profiles").is_none());
    assert!(matches!(Mode::from_prior(&v2)?, Mode::Upgrade(_)));

    // v2 carrying profiles is invalid, never skipped.
    let mut bad = v2.clone();
    bad["profiles"] = profiles.clone();
    assert!(Mode::from_prior(&bad).is_err());

    Ok(())
}

#[test]
fn upgrade_rejects_malformed_profiles_without_disclosing_values() -> Result<()> {
    use receipt::Mode;
    let hash = "a".repeat(64);
    let v4 = json!({"version":4,"boot":"00000000-0000-4000-8000-000000000001",
        "source":[hash, hash],"target":[hash, "b".repeat(64)],
        "destination":upgrade::destination()});
    let secret = "A".repeat(64);
    assert!(Mode::from_prior(&v4).is_err());
    let mut valid = v4.clone();
    valid["profiles"] = json!({"display.json":hash});
    assert!(matches!(Mode::from_prior(&valid)?, Mode::Upgrade(_)));
    for field in [
        json!(null),
        json!([]),
        json!("x"),
        json!({}),
        json!({"mqtt.json": hash}),
        json!({"display.json": null}),
        json!({"display.json": 1}),
        json!({"display.json": "short"}),
        json!({"display.json": secret}),
        json!({"display.json": hash, "other.json": hash}),
        json!({"display.json": format!("{hash}\n{hash}  mqtt.json")}),
    ] {
        let mut prior = v4.clone();
        prior["profiles"] = field;
        let err = Mode::from_prior(&prior)
            .err()
            .context("accepted")?
            .to_string();
        assert!(!err.contains(&secret) && !err.contains(&hash));
    }
    Ok(())
}
#[test]
fn promotion_requires_known_panel_stage_and_both_releases() -> Result<()> {
    let active = json!(["a".repeat(64), "b".repeat(64)]);
    let target = json!(["c".repeat(64), "d".repeat(64)]);
    let first = "00000000-0000-4000-8000-000000000001";
    let second = "00000000-0000-4000-8000-000000000002";
    let profiles = json!({"display.json":"e".repeat(64)});
    let mut prior = json!({"version":3,"kind":"promotion","boot":first,
        "profiles":profiles,"source":active,"target":target});
    for path in [promote::destination(), promote::previous_destination()] {
        prior["destination"] = json!(path);
        assert!(
            matches!(receipt::Mode::from_prior(&prior)?, receipt::Mode::Promotion(dir) if dir == path)
        );
    }
    receipt::verify_restart(Some(&prior), second, &profiles)?;
    receipt::verify_transition(&prior, second, &target, &active, "base")?;
    assert!(receipt::verify_restart(Some(&prior), first, &profiles).is_err());
    assert!(receipt::verify_restart(Some(&prior), second, &json!({})).is_err());
    assert!(receipt::verify_transition(&prior, second, &active, &target, "base").is_err());
    for (field, value) in [
        ("destination", json!(upgrade::destination())),
        (
            "destination",
            json!(format!("{}/next", promote::destination())),
        ),
        ("kind", json!("restart")),
        ("source", Value::Null),
        ("target", active),
        ("target", json!(["bad", "bad"])),
        ("profiles", Value::Null),
    ] {
        let mut bad = prior.clone();
        bad[field] = value;
        assert!(receipt::Mode::from_prior(&bad).is_err(), "{field}");
    }
    Ok(())
}
#[test]
fn restart_requires_new_boot_same_base_and_profiles() -> Result<()> {
    use receipt::{parse_profiles, restart, Mode};
    let first = "00000000-0000-4000-8000-000000000001";
    let next = "00000000-0000-4000-8000-000000000002";
    let hash = "a".repeat(64);
    let active = json!([hash, "b".repeat(64)]);
    let display = format!("{hash}  display.json");
    let profiles = parse_profiles(&format!(
        "{display}\n{hash}  weather.json\n{hash}  forecast.addr\n{hash}  mqtt.json"
    ))?;
    let prior = restart(None, first, &active, "base", &profiles)?;
    assert!(matches!(Mode::from_prior(&prior)?, Mode::Restart));
    assert!(prior.get("target").is_none() && prior.get("destination").is_none());
    assert!(restart(None, first, &active, "trial", &profiles).is_err());
    let check = |boot, pair: &Value, panel, settings: &Value| {
        restart(Some(&prior), boot, pair, panel, settings)
    };
    check(next, &active, "base", &profiles)?;
    assert!(check(first, &active, "base", &profiles).is_err());
    assert!(check("invalid", &active, "base", &profiles).is_err());
    assert!(check(next, &active, "trial", &profiles).is_err());
    for i in [0, 1] {
        let mut changed = active.clone();
        changed[i] = json!("c".repeat(64));
        assert!(check(next, &changed, "base", &profiles).is_err());
    }
    for file in ["display.json", "weather.json", "forecast.addr", "mqtt.json"] {
        let mut changed = profiles.clone();
        changed[file] = json!("b".repeat(64));
        assert!(check(next, &active, "base", &changed).is_err());
    }
    let defaults = parse_profiles(&display)?;
    assert!(check(next, &active, "base", &defaults).is_err());
    let prior = restart(None, first, &active, "base", &defaults)?;
    restart(Some(&prior), next, &active, "base", &defaults)?;
    assert!(restart(Some(&prior), next, &active, "base", &profiles).is_err());
    for invalid in [
        String::new(),
        format!("{display}\n{display}"),
        format!("{display}\nPRIVATE"),
    ] {
        assert!(!parse_profiles(&invalid)
            .unwrap_err()
            .to_string()
            .contains("PRIVATE"));
    }
    Ok(())
}

fn row(slot: i64) -> Value {
    json!([slot, 500, 20, 45, 10, null, slot - 200])
}

#[test]
fn snapshots_reject_duplicate_quarters_and_corrections() -> Result<()> {
    let old = json!({"pm25":false, "now_ms":MID, "rows":[row(MID)],
        "display_changes":[row(MID)]});
    let new = json!({"pm25":false,"now_ms":MID+STEP,"boot_ms":MID,"last_slot":MID,
        "rows":[row(MID)],"display_changes":[row(MID)]});
    assert_eq!(receipt::continuity(&old, &new, false)?, 1);
    for key in ["rows", "display_changes"] {
        let mut duplicate = old.clone();
        duplicate[key] = json!([row(MID), row(MID)]);
        assert!(
            receipt::continuity(&duplicate, &new, false).is_err(),
            "{key}"
        );
        let mut duplicate = new.clone();
        duplicate[key] = json!([row(MID), row(MID)]);
        assert!(
            receipt::continuity(&old, &duplicate, false).is_err(),
            "{key}"
        );
    }
    Ok(())
}

#[test]
fn restart_preserves_display_corrections_only_for_retained_quarters() -> Result<()> {
    let last = MID + STEP;
    let expired = last - 31 * DAY;
    let corrected = |slot| json!([slot, 525, 21, 45, 10, null, slot - 200]);
    let mut old = json!({"pm25":false, "now_ms":MID, "rows":[row(expired),row(MID)],
        "display_changes":[corrected(expired),corrected(MID)]});
    let mut new = json!({"pm25":false,"now_ms":last+500,"boot_ms":MID+1000,"last_slot":last,
        "history_day_starts":true,"rows":[row(MID),row(last)],
        "display_changes":[corrected(MID),corrected(last)]});
    assert_eq!(receipt::continuity(&old, &new, true)?, 1);
    for changed in [Value::Null, json!([]), json!([row(MID)])] {
        new["display_changes"] = changed;
        assert!(receipt::continuity(&old, &new, false).is_err());
    }
    new["display_changes"] = json!([corrected(MID)]);
    old["display_changes"] = json!([]);
    assert!(receipt::continuity(&old, &new, true).is_err());
    // Older receipts only captured raw samples.
    old.as_object_mut().unwrap().remove("display_changes");
    assert_eq!(receipt::continuity(&old, &new, true)?, 1);
    Ok(())
}
#[test]
fn rolling_retention() -> Result<()> {
    for (n, calendar) in [(2880, false), (2976, true)] {
        let last = MID + 29 * DAY + 12 * STEP;
        let boundary = last - (n - 1) * STEP;
        let old = json!({"pm25":false,"rows":[row(boundary-STEP),row(boundary),row(MID)],"now_ms":last-2*STEP,"baseline":{"status":"missing"}});
        let mut new = json!({"pm25":false,"boot_ms":last-STEP,"last_slot":last,"now_ms":last+STEP,"history_day_offset":true,"history_day_starts":calendar,"rows":[row(boundary),row(MID),row(last)]});
        assert_eq!(receipt::continuity(&old, &new, true)?, 2);
        new["rows"] = json!([row(MID), row(last)]);
        assert!(receipt::continuity(&old, &new, true).is_err());
        new[if calendar {
            "history_day_starts"
        } else {
            "history_day_offset"
        }] = json!(false);
        assert_eq!(receipt::continuity(&old, &new, true)?, 1);
    }
    Ok(())
}
#[test]
fn after_needs_a_measurement_and_accepts_zero_during_warmup() -> Result<()> {
    let last = MID + STEP;
    let old = json!({"pm25":false, "now_ms":MID, "rows":[row(MID)]});
    let mut new = json!({"pm25":false,"now_ms":last+500,"boot_ms":MID+1000,"last_slot":last,
        "history_day_starts":true,"rows":[row(MID),[last,null,null,null,null,null,last]]});
    assert_eq!(receipt::continuity(&old, &new, false)?, 1);
    assert!(receipt::continuity(&old, &new, true).is_err());
    // Missing CO2, warming TVOC and disabled PM2.5 don't invalidate a real temperature.
    new["rows"][1][2] = json!(0.0);
    assert_eq!(receipt::continuity(&old, &new, true)?, 1);
    Ok(())
}
#[test]
fn receipt_and_new_observation() -> Result<()> {
    let last = MID + 29 * DAY;
    let empty = json!([MID + STEP, null, null, null, null, null, MID + STEP]);
    let mut retained = row(MID);
    retained[5] = json!(0);
    let old = json!({"pm25":false,"rows":[row(MID-STEP),retained,empty],"now_ms":last-2*STEP,
 "baseline":{"status":"valid","saved_s":last/1000-300},"baseline_hash":"a"});
    let mut new = old.clone();
    new["boot_ms"] = json!(last - STEP);
    new["last_slot"] = json!(last);
    new["now_ms"] = json!(last + 5000);
    new["rows"] = json!([retained, empty]);
    assert_eq!(receipt::continuity(&old, &new, false)?, 2);
    assert!(receipt::continuity(&old, &new, true).is_err());
    new["rows"] = json!([retained, empty, row(last)]);
    assert_eq!(receipt::continuity(&old, &new, true)?, 2);
    for (k, bad) in [
        ("last_slot", Value::Null),
        ("last_slot", json!(last - STEP)),
        ("rows", json!([retained, row(last)])),
        ("boot_ms", json!(last - 1000)),
        ("boot_ms", json!(last - 2 * STEP - 3000)),
        ("pm25", json!(true)),
        ("baseline_hash", json!("b")),
        ("baseline", json!({"status":"missing"})),
    ] {
        let mut changed = new.clone();
        changed[k] = bad;
        assert!(receipt::continuity(&old, &changed, true).is_err(), "{k}");
    }
    for (i, bad) in [(5, Value::Null), (6, json!(MID))] {
        let mut changed = new.clone();
        changed["rows"][0][i] = bad;
        assert!(receipt::continuity(&old, &changed, true).is_err());
    }
    new["baseline"]["saved_s"] = json!(last / 1000);
    new["baseline_hash"] = json!("b");
    assert_eq!(receipt::continuity(&old, &new, true)?, 2);
    Ok(())
}
#[test]
fn refresh_keeps_pending_promotion_and_old_quarters() -> Result<()> {
    let (active, target) = (
        json!(["a".repeat(64), "b".repeat(64)]),
        json!(["c".repeat(64), "d".repeat(64)]),
    );
    let next = MID + STEP;
    let old = json!({"version":3,"kind":"promotion","boot":"00000000-0000-4000-8000-000000000001",
        "source":active,"target":target,"profiles":{"display.json":"e".repeat(64)},
        "destination":promote::destination(),"pm25":false,"now_ms":MID+500,
        "rows":[row(MID-STEP),row(MID)]});
    let mut new = old.clone();
    new["now_ms"] = json!(next + 500);
    new["last_slot"] = json!(next);
    assert_eq!(receipt::verify_refresh(&old, &new)?, 2);
    new["rows"] = json!([row(MID - STEP), row(MID), row(next)]);
    assert_eq!(receipt::verify_refresh(&old, &new)?, 2);
    let mut edited = row(MID);
    edited[1] = json!(501);
    for (k, bad) in [
        ("boot", json!("00000000-0000-4000-8000-000000000002")),
        ("source", target.clone()),
        ("target", active.clone()),
        ("profiles", json!({"display.json":"f".repeat(64)})),
        ("version", json!(2)),
        ("kind", json!("restart")),
        ("destination", json!(promote::previous_destination())),
        ("pm25", json!(true)),
        ("now_ms", json!(MID)),
        ("rows", json!([row(MID), row(next)])),
        ("rows", json!([row(MID - STEP), edited, row(next)])),
    ] {
        let mut changed = new.clone();
        changed[k] = bad;
        assert!(receipt::verify_refresh(&old, &changed).is_err(), "{k}");
    }
    Ok(())
}
