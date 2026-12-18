use super::*;
use device_paths::CONFIG;
use std::collections::BTreeMap;

const LEGACY_UPGRADE_VERSION: u64 = 2;
const RESTART_VERSION: u64 = 3;
// Dropping the profiles field must not silently turn a new receipt into a legacy one.
const UPGRADE_VERSION: u64 = 4;

pub(super) enum Mode {
    Upgrade(String),
    Restart,
    Promotion(String),
    RefreshPromotion(String),
}

impl Mode {
    pub(super) fn from_prior(prior: &Value) -> Result<Self> {
        if prior["version"] == RESTART_VERSION {
            ensure!(
                prior["profiles"].is_object() && prior["boot"].as_str().is_some_and(valid_boot),
                "invalid restart receipt"
            );
            if prior["kind"] == "promotion" {
                let stage = [promote::destination(), promote::previous_destination()]
                    .into_iter()
                    .find(|path| prior["destination"] == *path)
                    .context("unknown panel promotion destination")?;
                ensure!(
                    valid_release(&prior["source"])
                        && valid_release(&prior["target"])
                        && prior["target"] != prior["source"],
                    "invalid promotion target"
                );
                return Ok(Self::Promotion(stage));
            }
            ensure!(
                prior["kind"] == "restart"
                    && prior.get("destination").is_none()
                    && prior.get("target").is_none(),
                "invalid restart receipt"
            );
            Ok(Self::Restart)
        } else {
            Ok(Self::Upgrade(destination(prior)?))
        }
    }
}

fn valid_boot(boot: &str) -> bool {
    pattern!(r"^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$").is_match(boot)
}
fn valid_release(value: &Value) -> bool {
    let Some(pair) = value.as_array() else {
        return false;
    };
    pair.len() == 2
        && pair.iter().all(|v| {
            v.as_str()
                .is_some_and(|s| pattern!(r"^[a-f0-9]{64}$").is_match(s))
        })
}

fn profiles() -> Result<Value> {
    // The panel falls back to forecast.addr when weather.json is absent.
    let hashes = checked(format!(
        r#"
test ! -L {CONFIG}
cd {CONFIG}
test -f display.json
for file in display.json weather.json forecast.addr mqtt.json; do
    test ! -L "$file"
    if test -e "$file"; then
        test -f "$file"
        sha256sum "$file"
    fi
done
"#
    ))
    .map_err(|_| anyhow::anyhow!("could not verify profile checksums"))?;
    parse_profiles(&hashes)
}

fn valid_profile(name: &str, hash: &str) -> bool {
    matches!(
        name,
        "display.json" | "weather.json" | "forecast.addr" | "mqtt.json"
    ) && pattern!(r"^[a-f0-9]{64}$").is_match(hash)
}

pub(super) fn parse_profiles(hashes: &str) -> Result<Value> {
    let mut profiles = json!({});
    for line in hashes.lines() {
        let (hash, name) = line
            .split_once("  ")
            .filter(|(hash, name)| valid_profile(name, hash))
            .context("invalid profile checksum")?;
        ensure!(profiles.get(name).is_none(), "duplicate profile checksum");
        profiles[name] = json!(hash);
    }
    ensure!(
        profiles.get("display.json").is_some(),
        "missing display checksum"
    );
    Ok(profiles)
}

pub(super) fn restart(
    prior: Option<&Value>,
    boot: &str,
    active: &Value,
    panel: &str,
    profiles: &Value,
) -> Result<Value> {
    verify_restart(prior, boot, profiles)?;
    ensure!(panel == "base", "restart requires the base panel");
    if let Some(prior) = prior {
        ensure!(prior["source"] == *active, "base release changed");
    }
    Ok(
        json!({"version":RESTART_VERSION,"kind":"restart","profiles":profiles,"boot":boot,"source":active}),
    )
}

pub(super) fn verify_restart(prior: Option<&Value>, boot: &str, profiles: &Value) -> Result<()> {
    ensure!(valid_boot(boot), "invalid boot id");
    if let Some(prior) = prior {
        ensure!(prior["boot"] != boot, "same boot, cannot confirm a restart");
        ensure!(
            prior["profiles"] == *profiles,
            "display, weather or MQTT profile changed"
        );
    }
    Ok(())
}

pub(super) fn destination(prior: &Value) -> Result<String> {
    ensure!(
        prior["version"] != 1,
        "history receipt version 1 belongs to upgrade-03"
    );
    if prior["version"] == LEGACY_UPGRADE_VERSION {
        ensure!(
            prior.get("profiles").is_none(),
            "invalid legacy upgrade receipt"
        );
    } else {
        ensure!(
            prior["version"] == UPGRADE_VERSION,
            "unexpected history receipt version"
        );
        ensure!(
            prior["boot"].as_str().is_some_and(valid_boot)
                && valid_release(&prior["source"])
                && valid_release(&prior["target"])
                && prior["source"] != prior["target"],
            "invalid upgrade receipt"
        );
        let saved = prior["profiles"]
            .as_object()
            .context("missing upgrade profiles")?;
        ensure!(
            saved.contains_key("display.json")
                && saved
                    .iter()
                    .all(|(name, hash)| hash.as_str().is_some_and(|s| valid_profile(name, s))),
            "invalid upgrade profile checksums"
        );
    }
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
pub(super) fn upgrade_snapshot(
    stage: &str,
    target: &Value,
    boot: &str,
    active: &Value,
    prior: Option<&Value>,
    read: impl FnOnce() -> Result<Value>,
) -> Result<Value> {
    let mut receipt = json!({"destination":stage,"target":target,"boot":boot,"source":active});
    if prior.is_some_and(|p| p["version"] == LEGACY_UPGRADE_VERSION && p.get("profiles").is_none())
    {
        receipt["version"] = json!(LEGACY_UPGRADE_VERSION);
    } else {
        let current = read()?;
        verify_restart(prior, boot, &current)?;
        receipt["version"] = json!(UPGRADE_VERSION);
        receipt["profiles"] = current;
    }
    Ok(receipt)
}

fn upgrade_receipt(
    work: &str,
    stage: &str,
    bundle: Option<&Path>,
    prior: Option<&Value>,
    boot: &str,
    active: &Value,
) -> Result<Value> {
    let target = if let Some(prior) = prior {
        verify_transition(
            prior,
            boot,
            active,
            &identity(&format!("{stage}/previous"))?,
            &panel_version(work)?,
        )?;
        prior["target"].clone()
    } else {
        let bundle = bundle.context("missing bundle")?;
        let target = identity(&format!("{stage}/next"))?;
        ensure!(
            target != *active
                && target == json!([sha(bundle.join("manifest"))?, sha(bundle.join("launcher"))?]),
            "unexpected staged release"
        );
        target
    };
    upgrade_snapshot(stage, &target, boot, active, prior, profiles)
}

pub fn transition(
    work: &str,
    mode: &Mode,
    artifact: Option<&Path>,
    prior: Option<&Value>,
) -> Result<Value> {
    let raw = checked("cat /proc/sys/kernel/random/boot_id; date +%s; cut -d' ' -f1 /proc/uptime")?;
    let vals = raw.split_whitespace().collect::<Vec<_>>();
    let [boot, seconds, uptime] = vals[..] else {
        bail!("invalid boot metadata")
    };
    // Fail before looking for a retained release that only exists after the switch.
    if let Some(prior) = prior {
        ensure!(prior["boot"] != boot, "same boot, cannot confirm a restart");
    }
    let uptime = Duration::try_from_secs_f64(uptime.parse()?)?;
    let boot_ms = seconds.parse::<i64>()? * 1000 - i64::try_from(uptime.as_millis())?;
    if matches!(mode, Mode::RefreshPromotion(_)) {
        ensure!(prior.is_none(), "refresh cannot verify a restart");
        promote::verify_armed(work)?;
    } else if matches!(mode, Mode::Promotion(_)) && prior.is_none() {
        promote::verify_pending(work, artifact.context("missing local panel")?)?;
    } else {
        checked(format!(
            "test ! -L {START}\ntest -x {START}\ntest {START} -ef {ROOT}/launcher"
        ))?;
    }
    let active = identity(ROOT)?;
    let mut receipt = match mode {
        Mode::Restart => restart(prior, boot, &active, &panel_version(work)?, &profiles()?)?,
        Mode::Upgrade(stage) => upgrade_receipt(work, stage, artifact, prior, boot, &active)?,
        Mode::Promotion(stage) | Mode::RefreshPromotion(stage) => {
            let profiles = profiles()?;
            verify_restart(prior, boot, &profiles)?;
            let target = if let Some(prior) = prior {
                verify_transition(
                    prior,
                    boot,
                    &active,
                    &identity(&format!("{stage}/previous"))?,
                    &panel_version(work)?,
                )?;
                active.clone()
            } else {
                identity(&format!("{stage}/next"))?
            };
            json!({"version":RESTART_VERSION,"kind":"promotion","profiles":profiles,
                "destination":stage,"boot":boot,"source":active,"target":target})
        }
    };
    let display = checked(format!(
        "test -f {DISPLAY}\ntest ! -L {DISPLAY}\ncat {DISPLAY}"
    ))
    .map_err(|_| anyhow::anyhow!("could not read display profile"))?;
    let profile: Value = serde_json::from_str(&display)?;
    ensure!(
        profile["version"] == 1 && profile["pm25_enabled"].is_boolean(),
        "invalid PM2.5 profile"
    );
    receipt["boot_ms"] = json!(boot_ms);
    receipt["pm25"] = profile["pm25_enabled"].clone();
    Ok(receipt)
}
pub fn sensors(state: &Value, enabled: bool) -> Result<()> {
    let pm = &state["sensors"]["pm25"];
    // The owner's night schedule powers an enabled sensor off between runs.
    let paused = pm["pm25_paused"] == true;
    if enabled && !paused {
        ensure!(
            pm["status"] == "collecting" && pm["powered"] == true && pm["value"].is_number(),
            "waiting for enabled PM2.5"
        )
    } else {
        ensure!(
            enabled == paused
                && pm["status"] == "disabled"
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
// Store only the corrected slots. An empty array confirms that the display
// matched the raw readings, while older snapshots lack this field entirely.
pub(super) fn display_changes(raw: &[Point], displayed: &[Point]) -> Result<Value> {
    ensure!(
        raw.len() == displayed.len(),
        "different display history length"
    );
    let mut changes = Vec::new();
    for (sample, shown) in raw.iter().zip(displayed) {
        ensure!(
            (sample.slot, sample.observed) == (shown.slot, shown.observed),
            "display observation mismatch"
        );
        if sample.values != shown.values {
            changes.push(shown.row());
        }
    }
    Ok(Value::Array(changes))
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
pub(super) fn verify_refresh(old: &Value, new: &Value) -> Result<usize> {
    ensure!(
        matches!(Mode::from_prior(old)?, Mode::Promotion(_)),
        "expected a verified promotion snapshot"
    );
    for key in [
        "version",
        "kind",
        "boot",
        "destination",
        "source",
        "target",
        "profiles",
    ] {
        ensure!(old[key] == new[key], "promotion changed: {key}");
    }
    ensure!(
        mark("now_ms", new)? > mark("now_ms", old)?,
        "snapshot is not newer"
    );
    retained_history(old, new, None)
}

pub fn continuity(old: &Value, new: &Value, require_new: bool) -> Result<usize> {
    let now = mark("now_ms", old)?;
    let boot = mark("boot_ms", new)?;
    ensure!(
        mark("now_ms", new)? > now && boot >= now.saturating_sub(2000),
        "inconsistent boot time"
    );
    retained_history(old, new, require_new.then_some((boot + 1000).max(now)))
}

fn retained_history(old: &Value, new: &Value, observed_after: Option<i64>) -> Result<usize> {
    ensure!(old["pm25"] == new["pm25"], "PM2.5 profile changed");
    let last = mark("last_slot", new)?;
    let cutoff = if new["history_day_starts"] == true {
        last - 31 * DAY + STEP
    } else if new["history_day_offset"] == true {
        last - 30 * DAY + STEP
    } else {
        (last + OFFSET).div_euclid(DAY) * DAY - OFFSET - 29 * DAY
    };
    let rows = |v: &Value, key: &str| -> Result<BTreeMap<_, _>> {
        let mut entries = BTreeMap::new();
        for sample in v[key]
            .as_array()
            .with_context(|| format!("missing receipt {key}"))?
        {
            let (slot, values, at) = row(sample)?;
            ensure!(
                entries.insert(slot, (values, at)).is_none(),
                "duplicate quarter in {key} at {slot}"
            );
        }
        Ok(entries)
    };
    let retained = rows(new, "rows")?;
    let previous = rows(old, "rows")?;
    let corrections = if old.get("display_changes").is_some() {
        Some((rows(old, "display_changes")?, rows(new, "display_changes")?))
    } else {
        None
    };
    let mut count = 0;
    for (s, r) in previous.range(cutoff..) {
        ensure!(retained.get(s) == Some(r), "lost or changed quarter {s}");
        if let Some((before, after)) = &corrections {
            ensure!(
                before.get(s) == after.get(s),
                "display correction changed at quarter {s}"
            );
        }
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
    if let Some(after) = observed_after {
        let (slot, (values, observed)) = retained.last_key_value().context("empty archive")?;
        ensure!(
            *observed > after
                && slot > previous.last_key_value().unwrap().0
                && values.iter().any(Option::is_some),
            "waiting for a new quarter observed after boot"
        );
    }
    Ok(count)
}
