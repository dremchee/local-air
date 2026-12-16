use super::*;
use std::collections::BTreeMap;

const VERSION: u64 = 2;

pub(super) fn destination(prior: &Value) -> Result<String> {
    ensure!(
        prior["version"] != 1,
        "history receipt version 1 belongs to upgrade-03"
    );
    ensure!(
        prior["version"] == VERSION,
        "unexpected history receipt version"
    );
    // Only return a compiled-in path. Receipts never provide shell arguments.
    [upgrade::destination(), upgrade::previous_destination()]
        .into_iter()
        .find(|stage| prior["destination"].as_str() == Some(stage.as_str()))
        .context("unknown history receipt destination")
}

fn identity(dir: &str) -> Result<Value> {
    let raw = checked(format!(
        r#"
test -d {dir}
test ! -L {dir}
cd {dir}
for file in keep manifest launcher local-air air-display original appliance-guard.sh; do
 test -f "$file"
 test ! -L "$file"
done
sha256sum -c manifest >/dev/null
sha256sum manifest launcher
"#
    ))?;
    let hash = pattern!(r"^([a-f0-9]{64})  manifest\n([a-f0-9]{64})  launcher$")
        .captures(&raw)
        .context("invalid release checksums")?;
    Ok(json!([&hash[1], &hash[2]]))
}
pub(super) fn verify_transition(
    prior: &Value,
    boot: &str,
    active: &Value,
    retained: &Value,
    panel: &str,
) -> Result<()> {
    ensure!(
        prior["boot"] != boot,
        "same boot, cannot confirm an upgrade"
    );
    ensure!(
        *active == prior["target"] && panel == "base" && *retained == prior["source"],
        "unexpected running or retained release"
    );
    Ok(())
}
pub fn transition(
    work: &str,
    stage: &str,
    bundle: Option<&Path>,
    prior: Option<&Value>,
) -> Result<Value> {
    let raw = checked("cat /proc/sys/kernel/random/boot_id; date +%s; cut -d' ' -f1 /proc/uptime")?;
    let vals = raw.split_whitespace().collect::<Vec<_>>();
    let [boot, seconds, uptime] = vals[..] else {
        bail!("invalid boot metadata")
    };
    let uptime = Duration::try_from_secs_f64(uptime.parse()?)?;
    let boot_ms = seconds.parse::<i64>()? * 1000 - i64::try_from(uptime.as_millis())?;
    checked(format!("test {START} -ef {ROOT}/launcher"))?;
    let active = identity(ROOT)?;
    let target = if let Some(prior) = prior {
        verify_transition(
            prior,
            boot,
            &active,
            &identity(&format!("{stage}/previous"))?,
            &panel_version(work)?,
        )?;
        prior["target"].clone()
    } else {
        let bundle = bundle.context("missing bundle")?;
        let target = identity(&format!("{stage}/next"))?;
        ensure!(
            target != active
                && target == json!([sha(bundle.join("manifest"))?, sha(bundle.join("launcher"))?]),
            "unexpected staged release"
        );
        target
    };
    let profile: Value = serde_json::from_str(&checked(format!("cat {DISPLAY}"))?)?;
    ensure!(
        profile["version"] == 1 && profile["pm25_enabled"].is_boolean(),
        "invalid PM2.5 profile"
    );
    Ok(
        json!({"version":VERSION,"destination":stage,"boot":boot,"boot_ms":boot_ms,
            "pm25":profile["pm25_enabled"],"source":active,"target":target}),
    )
}
pub fn sensors(state: &Value, enabled: bool) -> Result<()> {
    let pm = &state["sensors"]["pm25"];
    if enabled {
        ensure!(
            pm["status"] == "collecting" && pm["powered"] == true && pm["value"].is_number(),
            "waiting for enabled PM2.5"
        )
    } else {
        ensure!(
            pm["status"] == "disabled"
                && pm["powered"] == false
                && pm.get("value") == Some(&Value::Null)
                && pm.get("raw") == Some(&Value::Null),
            "PM2.5 is not disabled"
        )
    }
    ensure!(
        feeds::current(state).iter().all(Option::is_some),
        "waiting for fresh CO2 and paired climate readings"
    );
    let tvoc = &state["sensors"]["tvoc"];
    if matches!(tvoc["status"].as_str(), Some("preparing" | "initializing")) {
        ensure!(
            tvoc.get("value") == Some(&Value::Null)
                && tvoc.get("raw") == Some(&Value::Null)
                && mark("remaining_ms", tvoc)? > 0,
            "invalid TVOC warmup"
        )
    } else {
        ensure!(
            tvoc["status"] == "collecting" && tvoc["value"].is_number(),
            "TVOC unavailable"
        )
    }
    println!(
        "PM2.5 {} TVOC {} remaining ms {}",
        pm["status"], tvoc["status"], tvoc["remaining_ms"]
    );
    Ok(())
}
fn row(v: &Value) -> Result<(i64, [Option<f64>; 5], i64)> {
    ensure!(
        v.as_array().is_some_and(|a| a.len() == 7),
        "invalid receipt row"
    );
    Ok((
        v[0].as_i64().context("missing slot")?,
        [
            number(&v[1])?,
            number(&v[2])?,
            number(&v[3])?,
            number(&v[4])?,
            number(&v[5])?,
        ],
        v[6].as_i64().context("missing observation")?,
    ))
}
pub fn continuity(old: &Value, new: &Value, require_new: bool) -> Result<usize> {
    ensure!(old["pm25"] == new["pm25"], "PM2.5 profile changed");
    let now = mark("now_ms", old)?;
    let boot = mark("boot_ms", new)?;
    ensure!(
        mark("now_ms", new)? > now && boot >= now.saturating_sub(2000),
        "inconsistent boot time"
    );
    let last = mark("last_slot", new)?;
    let cutoff = if new["history_day_starts"] == true {
        last - 31 * DAY + STEP
    } else if new["history_day_offset"] == true {
        last - 30 * DAY + STEP
    } else {
        (last + OFFSET).div_euclid(DAY) * DAY - OFFSET - 29 * DAY
    };
    let rows = |v: &Value| -> Result<BTreeMap<_, _>> {
        v["rows"]
            .as_array()
            .context("missing receipt rows")?
            .iter()
            .map(|v| {
                let (s, values, at) = row(v)?;
                Ok((s, (values, at)))
            })
            .collect()
    };
    let retained = rows(new)?;
    let previous = rows(old)?;
    let mut count = 0;
    for (s, r) in previous.range(cutoff..) {
        ensure!(retained.get(s) == Some(r), "lost or changed quarter {s}");
        count += 1;
    }
    ensure!(count > 0, "no overlapping quarters to verify");
    if old["baseline"]["status"] == "valid" {
        let a = mark("saved_s", &old["baseline"])?;
        let b = mark("saved_s", &new["baseline"]).unwrap_or(-1);
        ensure!(
            new["baseline"]["status"] == "valid"
                && (b > a || b == a && old["baseline_hash"] == new["baseline_hash"]),
            "TVOC baseline missing or changed without a newer save"
        )
    }
    if require_new {
        let (slot, (_, observed)) = retained.last_key_value().context("empty archive")?;
        ensure!(
            *observed > (boot + 1000).max(now) && slot > previous.last_key_value().unwrap().0,
            "waiting for a new quarter observed after boot"
        );
    }
    Ok(count)
}
