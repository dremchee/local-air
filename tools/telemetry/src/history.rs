//! Compare history feeds against a hash-checked SQLite copy, never a live database.
use super::*;
use cgs1_appliance::{promote, upgrade};
use device_paths::{DATA, DISPLAY, HISTORY};
use sha2::{Digest, Sha256};
pub(super) mod archive;
pub(super) mod feeds;
mod receipt;
use feeds::{Feed, Window};

const STEP: i64 = 900_000;
const DAY: i64 = 86_400_000;
const OFFSET: i64 = 10_800_000;
pub const CHANNELS: [&str; 5] = ["co2", "temperature", "humidity", "tvoc", "pm25"];

#[derive(Debug, PartialEq, Clone)]
pub struct Point {
    pub slot: i64,
    pub observed: i64,
    pub values: [Option<f64>; 5],
}
impl Point {
    fn row(&self) -> Value {
        let [a, b, c, d, e] = self.values;
        json!([self.slot, a, b, c, d, e, self.observed])
    }
}
fn onboard_clock() -> Result<i64> {
    let data = checked(format!(
        r#"
test ! -L {BASE}
test ! -L {DATA}
awk '$2=="/data" || $2=="{BASE}" || $2=="{DATA}" || $2=="{HISTORY}" {{print $1,$2,$3}}' /proc/mounts
date +%s"#
    ))?;
    let lines = data.lines().collect::<Vec<_>>();
    let ["/dev/rknand_data /data ext4", seconds] = lines[..] else {
        bail!("unexpected archive mount")
    };
    Ok(seconds.parse::<i64>()? * 1000)
}
fn rtc(raw: &str) -> Result<i64> {
    let lines = raw.lines().collect::<Vec<_>>();
    let [a, "rk816", b, c] = lines[..] else {
        bail!("expected RK816 clock readback")
    };
    let (a, b, c) = (a.parse::<i64>()?, b.parse::<i64>()?, c.parse::<i64>()?);
    ensure!(
        (0..=1).contains(&(c - a)),
        "system time changed during RTC check, retry"
    );
    ensure!(
        (a - 1..=c + 1).contains(&b),
        "RK816 and Linux clocks disagree"
    );
    Ok(b)
}
fn remote_digest() -> Result<String> {
    let out=checked(format!("test -f {HISTORY}\ntest ! -L {HISTORY}\ntest ! -s {HISTORY}-wal\ntest ! -s {HISTORY}-journal\nsha256sum {HISTORY}"))?;
    Ok(out
        .split_whitespace()
        .next()
        .context("missing archive hash")?
        .into())
}
fn preview(stage: &str, bundle: &Path) -> Result<Vec<Feed>> {
    let tmp = checked("mktemp -d /tmp/history.XXXXXX")?;
    ensure!(
        pattern!(r"^/tmp/history\.[A-Za-z0-9]{6}$").is_match(&tmp),
        "unexpected temporary directory"
    );
    let binary = format!("{tmp}/archive-reader");
    let outcome = (|| {
        checked(format!(
            "cp {stage}/next/air-service {binary}\n{}chmod 700 {binary}",
            pin(&binary, &sha(bundle.join("air-service"))?)
        ))?;
        [Window::Hours, Window::Days]
            .into_iter()
            .map(|window| {
                let data = serde_json::from_str(&checked(format!(
                    "cd {tmp} && ulimit -c 0 && ./archive-reader --device-history {}",
                    window.name()
                ))?)?;
                Ok(Feed {
                    window,
                    display: false,
                    data,
                    indexed: true,
                })
            })
            .collect()
    })();
    let cleanup = checked(format!("rm -f {binary} && rmdir {tmp}"));
    settle(
        outcome,
        cleanup,
        &format!("archive reader left in {tmp} until reboot"),
    )
}
fn get(url: &str) -> Result<Value> {
    Ok(serde_json::from_str(&checked(format!(
        "curl --noproxy '*' -fsS -m 2 'http://127.0.0.1:18787/v1/{url}'"
    ))?)?)
}

pub fn run(mut args: Args) -> Result<()> {
    let current = args.flag("--current");
    let before = args.path("--before")?;
    let before_restart = args.path("--before-restart")?;
    let display_file = args.path("--display")?;
    let refresh = args.path("--refresh-promotion")?;
    let after = args.path("--after")?;
    let startup = args.path("--startup")?;
    let bundle = args.path("--bundle")?;
    let export = args.path("--export-iso")?;
    args.done()?;
    ensure!(
        [
            current,
            before.is_some(),
            before_restart.is_some(),
            after.is_some(),
            startup.is_some()
        ]
        .into_iter()
        .filter(|m| *m)
        .count()
            <= 1,
        "only one history mode is allowed"
    );
    ensure!(
        before.is_some() == bundle.is_some(),
        "--before and --bundle must be used together"
    );
    ensure!(
        display_file.is_none() || before_restart.is_some(),
        "--display requires --before-restart"
    );
    ensure!(
        refresh.is_none() || (before_restart.is_some() && display_file.is_none()),
        "--refresh-promotion requires --before-restart without --display"
    );
    let refresh = refresh.map(read_json).transpose()?;
    let prior = after
        .as_ref()
        .or(startup.as_ref())
        .map(read_json)
        .transpose()?;
    let mode = if let Some(prior) = &prior {
        Some(receipt::Mode::from_prior(prior)?)
    } else if let Some(old) = &refresh {
        ensure!(
            matches!(receipt::Mode::from_prior(old)?, receipt::Mode::Promotion(stage)
                if stage == promote::destination()),
            "expected the current promotion snapshot"
        );
        Some(receipt::Mode::RefreshPromotion(promote::destination()))
    } else if display_file.is_some() {
        Some(receipt::Mode::Promotion(promote::destination()))
    } else if before_restart.is_some() {
        Some(receipt::Mode::Restart)
    } else {
        bundle
            .as_ref()
            .map(|_| receipt::Mode::Upgrade(upgrade::destination()))
    };
    let before = before.or(before_restart);
    for path in before.iter().chain(&export) {
        ensure!(
            !path.try_exists()? && !path.is_symlink(),
            "output already exists"
        )
    }
    if let (Some(x), Some(y)) = (&before, &export) {
        let resolve = |p: &Path| -> Result<PathBuf> {
            Ok(std::path::absolute(p)?
                .parent()
                .context("missing directory")?
                .canonicalize()?
                .join(p.file_name().context("missing filename")?))
        };
        ensure!(
            resolve(x)? != resolve(y)?,
            "export and receipt need separate paths"
        )
    }
    let promotion = matches!(
        mode,
        Some(receipt::Mode::Promotion(_) | receipt::Mode::RefreshPromotion(_))
    );
    let restart = promotion || matches!(mode, Some(receipt::Mode::Restart));
    let work = session()?;
    let ids = live_sample(&work)?.pids;
    let transition = mode
        .as_ref()
        .map(|mode| {
            receipt::transition(
                &work,
                mode,
                bundle.as_deref().or(display_file.as_deref()),
                prior.as_ref(),
            )
        })
        .transpose()?;
    let first = onboard_clock()?;
    let state = get("state")?;
    ensure!(state["clock_available"] != false, "history requires a date");
    ensure!(
        state["simulated"] == false && state["source"] == "direct",
        "expected physical station"
    );
    let now = mark("now_ms", &state)?;
    let shifted = state["history_day_offset"] == true;
    let calendar = state["history_day_starts"] == true;
    let indexed = state.get("indices").is_some();
    ensure!(
        !calendar || shifted,
        "missing day offset capability for calendar history"
    );
    ensure!(!shifted || indexed, "missing indices for shifted history");
    let temp = private_directory().tempdir()?;
    let path = temp.path().join("history.sqlite3");
    let digest = remote_digest()?;
    adb(&["pull", HISTORY, text(&path)?])?;
    let mut feeds = vec![];
    let mut fetch = |window: Window, display: bool| -> Result<()> {
        let prefix = if display { "display/" } else { "" };
        let data = get(&format!("history/{prefix}{}", window.query()))?;
        feeds.push(Feed {
            window,
            display,
            data,
            indexed,
        });
        Ok(())
    };
    fetch(Window::Hours, false)?;
    fetch(Window::Days, false)?;
    if shifted {
        for seconds in [-28_800, 20_700] {
            fetch(Window::Shift(seconds), false)?;
        }
    }
    let daily = if calendar {
        let days = Window::Calendar(feeds::calendar(now)?);
        fetch(days.clone(), false)?;
        days
    } else {
        Window::Days
    };
    let display = state["history_display"] == true;
    if display {
        fetch(Window::Hours, true)?;
        fetch(daily, true)?;
    }
    let live = feeds.len();
    if let (Some(dir), Some(receipt::Mode::Upgrade(stage))) = (&bundle, &mode) {
        feeds.extend(preview(stage, dir)?);
    }
    ensure!(
        digest == sha(&path)? && digest == remote_digest()? && live_sample(&work)?.pids == ids,
        "archive or session changed during comparison, retry"
    );
    let last = onboard_clock()?;
    let snapshots = std::iter::once(&state)
        .chain(feeds.iter().map(|f| &f.data))
        .collect::<Vec<_>>();
    let db = archive::open(&path)?;
    let rows = archive::points(&db, false)?;
    let age = archive::check_times(&db, &rows, first, last, &snapshots)?;
    let last_slot = archive::last_slot(&db, last)?;
    println!(
        "PASS /data ext4, device clock, maximum quarter sample age (ms) {}",
        age.map_or_else(|| "None".into(), |n| n.to_string())
    );
    if prior.is_some() || restart {
        ensure!(
            indexed && state["clock_available"] == true,
            "missing indices or unavailable clock"
        );
    }
    if current || prior.is_some() || restart {
        ensure!(
            state["clock_trusted"] == true,
            "station has not confirmed the clock yet"
        );
    }
    if current || restart {
        let readback = rtc(&checked(
            "date +%s\ncat /sys/class/rtc/rtc0/name /sys/class/rtc/rtc0/since_epoch\ndate +%s",
        )?)?;
        let time = archive::iso(readback * 1000)?;
        if current {
            let quarter = archive::current_quarter(&rows, last)?;
            println!(
                "PASS RK816 agrees with Linux at {time} latest quarter {}",
                archive::iso(quarter)?
            );
        } else {
            println!("PASS RK816 agrees with Linux at {time}");
        }
    }
    if indexed {
        let [poa, pmv] = feeds::derive(&feeds::current(&state));
        ensure!(
            state["indices"] == json!({"poa":poa,"pmv":pmv}),
            "current POA/PMV mismatch"
        );
    }
    let displayed = if display {
        archive::points(&db, true)?
    } else {
        vec![]
    };
    for f in &feeds {
        f.compare(&rows, &displayed, false)?
    }
    println!(
        "PASS live 24h and 30d, series {} quarters {}",
        if indexed { 7 } else { 5 },
        rows.len()
    );
    if shifted {
        for n in [-28_800, 20_700] {
            println!("PASS live 30d, day_offset_s {n} series 7")
        }
    }
    if calendar {
        println!("PASS live 30d, America/New_York calendar, series 7")
    }
    if display {
        println!(
            "PASS display 24h and 30d, corrected quarters {}",
            rows.iter()
                .zip(displayed.iter())
                .filter(|(a, b)| a != b)
                .count()
        )
    }
    if feeds.len() > live {
        println!("PASS staged 24h and 30d, seven series including POA and PMV")
    }
    let key = archive::state(&db, "baseline")?;
    let baseline = archive::status(key.as_deref(), now, false);
    println!("TVOC baseline {baseline}");
    println!(
        "Climate heat compensation {}",
        archive::status(archive::state(&db, "heat")?.as_deref(), now, true)
    );
    if let Some(row) = rows.last() {
        let channels: Value = CHANNELS
            .into_iter()
            .zip(row.values.map(|n| json!(n)))
            .collect();
        println!("latest {} {}", row.slot, channels);
    }
    if let Some(mut receipt) = transition {
        receipt::sensors(&state, receipt["pm25"] == true)?;
        let hash = key.map(|v| format!("{:x}", Sha256::digest(v.as_bytes())));
        ensure!(receipt.is_object(), "invalid receipt");
        receipt["rows"] = Value::Array(rows.iter().map(Point::row).collect());
        receipt["now_ms"] = now.into();
        receipt["last_slot"] = last_slot.into();
        receipt["baseline"] = baseline;
        receipt["history_day_offset"] = shifted.into();
        receipt["history_day_starts"] = calendar.into();
        receipt["baseline_hash"] = hash.into();
        if display {
            receipt["display_changes"] = receipt::display_changes(&rows, &displayed)?;
        }
        if let Some(output) = before {
            ensure!(!rows.is_empty(), "no quarters to compare");
            if let Some(old) = &refresh {
                let count = receipt::verify_refresh(old, &receipt)?;
                println!("PASS same boot, armed promotion and profiles, retained quarters {count}");
            }
            let mut file = std::io::BufWriter::new(create(&output)?);
            serde_json::to_writer(&mut file, &receipt)?;
            writeln!(file)?;
            file.flush()?;
            let event = if promotion {
                "promotion"
            } else if restart {
                "restart"
            } else {
                "upgrade"
            };
            println!("Saved pre-{event} receipt {}", output.display());
        } else {
            let count = receipt::continuity(
                prior.as_ref().context("missing prior receipt")?,
                &receipt,
                after.is_some(),
            )?;
            if promotion {
                println!("PASS promoted base panel, previous release and profiles, new boot does not prove a full power-off");
            } else if restart {
                println!(
                    "PASS same base release and profiles, new boot does not prove a full power-off"
                );
            }
            if after.is_some() && restart {
                println!("PASS retained quarters {count} and new observation after boot")
            } else if after.is_some() {
                println!("PASS new boot, retained release and quarters {count}")
            } else {
                println!("PASS boot and retained quarters {count} new writes still require --after")
            }
        }
    }
    if let Some(output) = export {
        archive::export(&output, &rows)?;
        println!("Saved ISO history {}", output.display())
    }
    Ok(())
}
#[cfg(test)]
mod tests;
