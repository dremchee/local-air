//! Offline scanout timing and paired samples of the active processes.
use super::*;
fn sample(work: &str) -> Result<Value> {
    let s = live_sample(work)?;
    let ids = s.pids.map(|id| id.to_string()).join(" ");
    parse_sample(&checked(commands::stats(work, &ids))?, s.cycle, s.displayed)
}
fn parse_sample(raw: &str, cycle: u64, displayed: u64) -> Result<Value> {
    let lines = raw.lines().collect::<Vec<_>>();
    ensure!(lines.len() == 15, "incomplete Linux memory statistics");
    let mut stats = json!({});
    let read = |i: usize| -> Result<Vec<u64>> {
        Ok(lines[i]
            .split_whitespace()
            .map(str::parse)
            .collect::<Result<_, _>>()?)
    };
    for (i, role) in ["supervisor", "station", "panel"].iter().enumerate() {
        let [pid, start, ticks] = read(2 + i * 3)?[..] else {
            bail!("incomplete stat")
        };
        let [rss, peak, v, n] = read(3 + i * 3)?[..] else {
            bail!("incomplete status")
        };
        stats[*role] = json!({"pid":pid,"start":start,"ticks":ticks,"rss_kib":rss,"peak_kib":peak,"pss_kib":lines[4+i*3].parse::<u64>()?,"voluntary":v,"involuntary":n});
    }
    let uptime = lines[0]
        .split_whitespace()
        .next()
        .context("uptime missing")?
        .parse::<f64>()?;
    ensure!(uptime.is_finite(), "invalid uptime");
    Ok(
        json!({"uptime":uptime,"cycle":cycle,"displayed":displayed,"panel":fields(lines[1])?,"processes":stats,"mali_total_bytes":lines[11].parse::<u64>()?,"brightness":lines[12].parse::<u64>()?,"autosleep":lines[13],"suspend_success":lines[14].parse::<u64>()?}),
    )
}
fn compare(a: &Value, b: &mut Value) -> Result<()> {
    let elapsed =
        b["uptime"].as_f64().context("uptime")? - a["uptime"].as_f64().context("uptime")?;
    ensure!(
        elapsed > 0.
            && mark("cycle", b)? > mark("cycle", a)?
            && mark("displayed", b)? > mark("displayed", a)?,
        "no monotonic progress"
    );
    let round = |x: f64| (x * 100.).round_ties_even() / 100.;
    let mut total = 0;
    for (role, data) in b["processes"]
        .as_object_mut()
        .context("missing processes")?
    {
        let old = &a["processes"][role];
        ensure!(
            data["pid"] == old["pid"] && data["start"] == old["start"],
            "{role} restarted"
        );
        for (counter, key) in [
            ("voluntary", "voluntary_per_s"),
            ("involuntary", "involuntary_per_s"),
            ("ticks", "cpu_one_core_percent"),
        ] {
            let delta = mark(counter, data)? - mark(counter, old)?;
            ensure!(delta >= 0, "{counter} counter went backwards");
            data[key] = round(delta as f64 / elapsed).into();
        }
        total += mark("pss_kib", data)?;
    }
    let frames = |v: &Value| -> Result<i64> {
        Ok(v["panel"]["frames"].as_str().context("frames")?.parse()?)
    };
    b["frames_delta"] = (frames(b)? - frames(a)?).into();
    b["suspends_delta"] = (mark("suspend_success", b)? - mark("suspend_success", a)?).into();
    b["elapsed_s"] = round(elapsed).into();
    b["total_pss_kib"] = total.into();
    Ok(())
}
pub fn process(mut args: Args) -> Result<()> {
    let seconds = args.seconds(60)?;
    args.done()?;
    ensure!(
        (8..=86400).contains(&seconds),
        "--seconds must be between 8 and 86400"
    );
    let work = session()?;
    let before = sample(&work)?;
    println!("{before}");
    sleep(Duration::from_secs(seconds));
    let mut after = sample(&work)?;
    compare(&before, &mut after)?;
    println!("{after}");
    Ok(())
}

struct Beat {
    at: u64,
    page: String,
    mode: String,
    cycle: i64,
    sample: i64,
    frames: u64,
}
fn summarize(raw: &str) -> Result<Value> {
    let mut lines = raw.lines();
    let info = fields(lines.next().context("missing header")?)?;
    let get =
        |k: &str| -> Result<u64> { Ok(info[k].as_str().context("missing timing field")?.parse()?) };
    let duration = get("duration_us")?;
    let gap = get("max_gap_us")?;
    let mut beats = Vec::<Beat>::new();
    let mut bounds = vec![];
    for line in lines {
        let mut parts = line.splitn(3, ' ');
        let kind = parts.next().context("record")?;
        let at = parts.next().context("time")?.parse::<u64>()?;
        let data = parts.next().context("missing data")?;
        match kind {
            "health" => {
                let f = fields(data)?;
                let s = |k: &str| f[k].as_str().context("missing heartbeat field");
                let b = Beat {
                    at,
                    page: s("page")?.into(),
                    mode: s("mode")?.into(),
                    cycle: s("cycle")?.parse()?,
                    sample: s("sample")?.parse()?,
                    frames: s("frames")?.parse()?,
                };
                ensure!(
                    at <= duration
                        && beats
                            .last()
                            .is_none_or(|p| p.at < at && p.cycle < b.cycle && p.frames <= b.frames),
                    "invalid health progress"
                );
                beats.push(b);
            }
            "flip" => {
                let end = data.parse::<u64>()?;
                ensure!(
                    at < end
                        && end <= duration
                        && end - at <= gap
                        && bounds.last().is_none_or(|&(_, b)| at >= b),
                    "invalid flip observations"
                );
                bounds.push((at, end))
            }
            _ => bail!("unexpected record"),
        }
    }
    ensure!(
        beats.len() >= 2 && bounds.len() as u64 == get("flips")?,
        "incomplete scanout trace"
    );
    let mut result = json!({"duration_us":duration,"max_gap_us":gap,"pages":beats.iter().map(|b|&b.page).collect::<Vec<_>>(),"modes":beats.iter().map(|b|&b.mode).collect::<Vec<_>>(),"cycles":beats.iter().map(|b|b.cycle).collect::<Vec<_>>(),"samples":beats.iter().map(|b|b.sample).collect::<Vec<_>>()});
    intervals(&mut result, &bounds);
    let mut best = &beats[0..0];
    for run in
        beats.split(|b| b.mode != "Active" || !matches!(b.page.as_str(), "Sensors" | "Quick"))
    {
        if run.len() > best.len() && run.iter().any(|b| b.page != run[0].page) {
            best = run
        }
    }
    if let (Some(first), Some(last)) = (best.first(), best.last()) {
        let window = bounds
            .iter()
            .copied()
            .filter(|&(a, b)| a >= first.at && b <= last.at)
            .collect::<Vec<_>>();
        let mut swipe = json!({"start_us":first.at,"end_us":last.at,"frames_delta":last.frames-first.frames,
        "max_sample_lag_cycles":best.iter().map(|b|b.cycle-b.sample).max(),"last_sample_lag_cycles":last.cycle-last.sample});
        intervals(&mut swipe, &window);
        result["sensors_quick"] = swipe;
    }
    Ok(result)
}
fn intervals(v: &mut Value, bounds: &[(u64, u64)]) {
    let centers = bounds
        .iter()
        .map(|&(a, b)| (a as f64 + b as f64) / 2.)
        .collect::<Vec<_>>();
    let (mut movement, pauses): (Vec<_>, Vec<_>) = centers
        .windows(2)
        .map(|w| w[1] - w[0])
        .partition(|&d| d <= 120000.);
    v["flips"] = bounds.len().into();
    v["intervals"] = movement.len().into();
    v["pauses_us"] = json!(pauses);
    let n = movement.len();
    if n != 0 {
        movement.sort_by(f64::total_cmp);
        v["median_us"] = ((movement[n / 2] + movement[(n - 1) / 2]) / 2.).into();
        v["p95_us"] = movement[(n - 1) * 95 / 100].into();
        v["longest_us"] = movement[n - 1].into();
        v["above_25ms"] = movement.iter().filter(|&&n| n > 25000.).count().into();
    }
}
fn capture(probe: &Path, seconds: u64) -> Result<String> {
    ensure!((10..=60).contains(&seconds), "expected 10..60 seconds");
    ensure!(
        probe.file_name().is_some_and(|n| n == "scanout_intervals"),
        "expected scanout_intervals"
    );
    let probe = probe.canonicalize()?;
    // adb push into the directory keeps this name on the CGS1.
    ensure!(
        probe.file_name().is_some_and(|n| n == "scanout_intervals"),
        "expected scanout_intervals, not a link to another name"
    );
    let hash = sha(&probe)?;
    let work = session()?;
    let version = panel_version(&work)?;
    let before = live_sample(&work)?;
    let tmp = checked("mktemp -d /tmp/air-scanout.XXXXXX")?;
    ensure!(
        pattern!(r"^/tmp/air-scanout\.[a-zA-Z0-9]{6}$").is_match(&tmp),
        "unexpected temporary directory"
    );
    let remote = format!("{tmp}/scanout_intervals");
    let data = (|| {
        // The CGS1's adbd cannot stat a path that does not exist yet, so
        // push into the existing directory rather than to a new file name.
        adb(&["push", text(&probe)?, &format!("{tmp}/")])?;
        checked(format!("{}chmod 700 {remote}", pin(&remote, &hash)))?;
        println!("Recording {seconds} seconds");
        checked_timeout(
            format!("cd {work}\nulimit -c 0\n{remote} {seconds}"),
            seconds + 15,
        )
    })();
    checked(format!("rm -f {remote}\nrmdir {tmp}"))?;
    let data = data?;
    let after = live_sample(&work)?;
    ensure!(
        before.pids == after.pids
            && session()? == work
            && panel_version(&work)? == version
            && after.cycle > before.cycle
            && after.displayed > before.displayed,
        "panel or station changed or stalled"
    );
    println!("panel {version} cycles {} {}", before.cycle, after.cycle);
    Ok(data)
}
pub fn scanout(mut a: Args) -> Result<()> {
    let seconds = a.seconds(24)?;
    let trace = a.path("--trace")?;
    let probe = a.path("--probe")?;
    let save = a.path("--save")?;
    a.done()?;
    let raw = match (trace, probe) {
        (Some(path), None) => fs::read_to_string(path)?,
        (None, Some(path)) => capture(&path, seconds)?,
        _ => bail!("provide either --trace FILE or --probe FILE"),
    };
    if let Some(file) = save {
        writeln!(create(file)?, "{}", raw.trim_end())?
    }
    println!("{}", summarize(&raw)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn snapshot(n: u64) -> Value {
        let mut raw = format!(
            "{}.25 20.0\ncycle=1 sample=1 frames=8 page=Sensors mode=Off fb=15\n",
            100 + 10 * n
        );
        for pid in 11..14 {
            raw.push_str(&format!(
                "{pid} 33 {}\n42 50 {} {}\n{pid}\n",
                90 + 15 * n,
                100 + 20 * n,
                3 + n
            ));
        }
        parse_sample(&(raw + "0\n5\noff\n0"), 11 + n, 10 + n).unwrap()
    }
    #[test]
    fn process() {
        let a = snapshot(0);
        let mut b = snapshot(1);
        compare(&a, &mut b).unwrap();
        let p = &b["processes"]["panel"];
        assert_eq!(p["voluntary_per_s"], 2.0);
        assert_eq!(p["involuntary_per_s"], 0.1);
        assert_eq!(p["cpu_one_core_percent"], 1.5);
        assert_eq!(b["total_pss_kib"], 36);
        assert_eq!(b["frames_delta"], 0);
        assert_eq!(b["suspends_delta"], 0);
        for key in ["pid", "start", "voluntary", "involuntary"] {
            let mut b = snapshot(1);
            b["processes"]["panel"][key] = 0.into();
            assert!(compare(&a, &mut b).is_err())
        }
    }
    #[test]
    fn scanout() {
        const DATA: &str = "duration_us=500000 max_gap_us=2100 flips=5
health 10 cycle=30 sample=30 frames=12 page=Sensors mode=Active fb=16
health 499000 cycle=32 sample=30 frames=17 page=Quick mode=Active fb=15
flip 1000 3000
flip 18000 20000
flip 52000 54000
flip 250000 252000
flip 266000 268000";
        let sample = summarize(DATA).unwrap();
        assert_eq!(sample["median_us"], 17000.);
        assert_eq!(sample["longest_us"], 34000.);
        assert_eq!(sample["pauses_us"], json!([198000.]));
        assert_eq!(sample["above_25ms"], 1);
        assert_eq!(sample["sensors_quick"]["max_sample_lag_cycles"], 2);
        for other in ["Menu", "Sensors", "Saver"] {
            assert!(summarize(&DATA.replace("Quick", other))
                .unwrap()
                .get("sensors_quick")
                .is_none())
        }
        assert_eq!(
            summarize(
                &DATA
                    .replace("health 10 ", "health 2000 ")
                    .replace("499000", "267000")
            )
            .unwrap()["sensors_quick"]["flips"],
            3
        );
        assert!(summarize(
            &DATA
                .split("flip ")
                .next()
                .unwrap()
                .replace("flips=5", "flips=0")
        )
        .unwrap()
        .get("median_us")
        .is_none());
        for (a, b) in [
            ("flips=5", "flips=6"),
            ("cycle=32", "cycle=1"),
            ("52000", "1000"),
            ("250000", "240000"),
            ("268000", "520000"),
            ("frames=17", "frames=0"),
        ] {
            assert!(summarize(&DATA.replace(a, b)).is_err())
        }
    }
}
