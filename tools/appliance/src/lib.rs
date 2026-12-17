//! Host-side commands for CGS1 4.1.8_0287. No command requests a reboot.
#![forbid(unsafe_code)]
use anyhow::{bail, ensure, Context, Result};
pub use device_paths::{BIN as ROOT, ROOT as BASE};
use device_paths::{BOOT, HISTORY, MQTT, UPDATES};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    thread::sleep,
    time::{Duration, Instant},
};

pub mod panel;
pub mod promote;
mod releases;
pub mod upgrade;
pub mod usb;
pub const START: &str = "/data/etc/init.d/start.sh";
pub const CONTROL: &str = "/tmp/air-appliance";
pub const ORIGINAL: &str = "c5fb99932f7095604278fd0634f3597f3678cff841ae8433438164a3ffd69a70";
const ARM: &str = "target/armv7-unknown-linux-musleabihf/release";
const FILES: [&str; 6] = [
    "original",
    "local-air",
    "air-display",
    "appliance-guard.sh",
    "manifest",
    "launcher",
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .into()
}
fn station() -> PathBuf {
    root().join("station").join(ARM).join("local-air")
}
fn display() -> PathBuf {
    root().join("panel").join(ARM).join("air-display")
}
fn template(name: &str) -> Result<String> {
    // The standalone USB installer has no source checkout on the user's computer.
    macro_rules! scripts {
        ($($file:literal),+) => {
            match name {
                $($file => include_str!(concat!("../../../station/scripts/appliance/", $file)),)+
                _ => bail!("unknown startup template"),
            }
        }
    }
    Ok(device_paths::render(scripts!(
        "appliance-guard.sh",
        "appliance-start.sh.in",
        "appliance-upgrade.sh.in",
        "appliance-wifi.sh"
    )))
}

/// Bound ADB's lifetime without blocking on a full stdout pipe.
pub fn adb(args: &[&str]) -> Result<String> {
    adb_timeout(args, 30)
}
#[cfg(test)]
pub fn adb_timeout(args: &[&str], _: u64) -> Result<String> {
    tests::staging::transport(args)
}
#[cfg(not(test))]
pub fn adb_timeout(args: &[&str], seconds: u64) -> Result<String> {
    use std::{
        io::{Read, Seek},
        process::Stdio,
    };
    let mut out = tempfile::tempfile()?;
    let mut command = Command::new("adb");
    if let Some(serial) = usb::SERIAL.get() {
        command.args(["-s", serial]);
    } else {
        command.arg("-d");
    }
    let mut child = command
        .args(args)
        .stderr(Stdio::null())
        .stdin(Stdio::null())
        .stdout(out.try_clone()?)
        .spawn()
        .context("start adb -d")?;
    let deadline = Instant::now() + Duration::from_secs(seconds);
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            bail!("ADB command timed out after {seconds}s");
        }
        sleep(Duration::from_millis(20));
    };
    out.rewind()?;
    let mut result = String::new();
    out.read_to_string(&mut result)?;
    let result = result.trim().replace("\r\n", "\n");
    // A failed device script prints which check stopped it; keep that text.
    ensure!(
        status.success(),
        "adb -d {} failed ({status}){}{result}",
        args[0],
        if result.is_empty() { "" } else { ": " }
    );
    Ok(result)
}
pub fn checked(script: impl AsRef<str>) -> Result<String> {
    checked_timeout(script, 30)
}
pub fn checked_timeout(script: impl AsRef<str>, seconds: u64) -> Result<String> {
    let script = format!(
        "set -e\numask 077\n{}\necho\necho VERIFIED",
        script.as_ref()
    );
    ensure!(
        script.len() + 6 < 4096,
        "shell script exceeds ADB command limit"
    );
    let output = adb_timeout(&["shell", &script], seconds)?;
    ensure!(
        output.lines().last() == Some("VERIFIED"),
        "CGS1 verification failed: {output}"
    );
    Ok(output.trim_end_matches("VERIFIED").trim().into())
}
fn path(p: &Path) -> Result<&str> {
    p.to_str().context("non UTF-8 file path")
}
fn push(files: &[PathBuf], dest: &str) -> Result<()> {
    let mut args = vec!["push"];
    for file in files {
        args.push(path(file)?);
    }
    args.push(dest);
    adb(&args)?;
    Ok(())
}
fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
pub fn sha(file: impl AsRef<Path>) -> Result<String> {
    let file = file.as_ref();
    Ok(digest(
        &fs::read(file).with_context(|| file.display().to_string())?,
    ))
}
fn valid_digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
fn check_tmp(s: &str, prefix: &str) -> Result<()> {
    ensure!(
        s.strip_prefix(prefix)
            .is_some_and(|r| r.len() == 6 && r.bytes().all(|c| c.is_ascii_alphanumeric())),
        "unexpected staging directory"
    );
    Ok(())
}
fn pin(path: &str, digest: &str) -> String {
    format!(
        r###"
test -f {path}
test ! -L {path}
test "$(sha256sum {path} | awk '{{print $1}}')" = {digest}
"###
    )
}
/// Combine a step with the cleanup that always runs after it. The step's own
/// error wins, so a USB drop reports the operation that failed rather than the
/// cleanup that could not reach the device. A cleanup failure after a successful
/// step is still an error, because whatever it left behind blocks later runs.
pub fn settle<T>(result: Result<T>, cleanup: Result<String>, leftover: &str) -> Result<T> {
    match (result, cleanup) {
        (result, Ok(_)) => result,
        (Ok(_), Err(e)) => Err(e.context(leftover.to_owned())),
        (Err(e), Err(_)) => {
            eprintln!("{leftover}");
            Err(e)
        }
    }
}

fn space_check() -> Result<()> {
    let probe = station().with_file_name("examples").join("appliance-space");
    let hash = sha(&probe)?;
    let tmp = checked("mktemp -d /tmp/air-space.XXXXXX")?;
    check_tmp(&tmp, "/tmp/air-space.")?;
    let result = (|| -> Result<()> {
        push(&[probe], &format!("{tmp}/"))?;
        let report = checked(format!(
            "cd {tmp}\n{}chmod 700 appliance-space\n./appliance-space",
            pin("appliance-space", &hash)
        ))?;
        let mut tokens = report.split_whitespace();
        let mut field = |name: &str| -> Result<u64> {
            Ok(tokens
                .next()
                .and_then(|s| s.strip_prefix(name))
                .context("invalid space report")?
                .parse()?)
        };
        field("free_kib=")?;
        let free = field("free_inodes=")?;
        field("total_inodes=")?;
        ensure!(
            tokens.next().is_none() && free >= 24,
            "insufficient free inodes for staged upgrade: {report}"
        );
        println!("{report}");
        Ok(())
    })();
    let cleanup = checked(format!(
        r###"rm -f {tmp}/appliance-space
rmdir {tmp}"###
    ));
    settle(
        result,
        cleanup,
        &format!("space probe left in {tmp} until reboot"),
    )
}

fn contains(data: &[u8], value: &str) -> bool {
    data.windows(value.len()).any(|b| b == value.as_bytes())
}
/// MQTT profile schema compiled into a binary. Builds from before the marker
/// share schema 1.
fn profile_schema(data: &[u8]) -> Result<u32> {
    const MARK: &[u8] = b"LOCAL_AIR_MQTT_PROFILE_SCHEMA_";
    let mut found = None;
    for (i, _) in data
        .windows(MARK.len())
        .enumerate()
        .filter(|(_, w)| *w == MARK)
    {
        let digits: Vec<u8> = data[i + MARK.len()..]
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .copied()
            .collect();
        let n: u32 = std::str::from_utf8(&digits)?
            .parse()
            .context("malformed MQTT profile schema marker")?;
        ensure!(
            found.replace(n).is_none_or(|old| old == n),
            "conflicting MQTT profile schema markers"
        );
    }
    Ok(found.unwrap_or(1))
}
fn check_release(station: &Path, display: &Path, guard: &Path) -> Result<()> {
    ensure!(
        profile_schema(&fs::read(station)?)? == profile_schema(&fs::read(display)?)?,
        "collector and display use different MQTT profile schemas"
    );
    let cold = contains(&fs::read(guard)?, "LOCAL_AIR_RTC_FAILED");
    let lock = template("appliance-wifi.sh")?.contains("wifi.lock");
    for (file, flag) in [(station, "--appliance"), (display, "--station-panel")] {
        let data = fs::read(file)?;
        device_paths::check_layout(&data).map_err(anyhow::Error::msg)?;
        ensure!(
            data.starts_with(b"\x7fELF\x01")
                && data.get(18..20) == Some(b"\x28\x00")
                && contains(&data, flag),
            "rebuild ARMv7 release: {}",
            file.display()
        );
        ensure!(
            !lock || contains(&data, "wifi.lock"),
            "rebuild ARMv7 release with shared Wi-Fi lock: {}",
            file.display()
        );
        ensure!(
            !cold
                || (contains(&data, "clock_available")
                    && (file != station || contains(&data, "LOCAL_AIR_RTC_FAILED"))),
            "rebuild ARMv7 release with cold clock support: {}",
            file.display()
        );
    }
    Ok(())
}
fn syntax(path: &Path) -> Result<()> {
    ensure!(
        Command::new("sh").arg("-n").arg(path).status()?.success(),
        "invalid shell syntax: {}",
        path.display()
    );
    Ok(())
}
fn generate(
    out: &Path,
    original: &Path,
    station: &Path,
    display: &Path,
    guard: &Path,
) -> Result<Vec<PathBuf>> {
    generate_for(out, original, station, display, guard, ORIGINAL)
}
fn generate_for(
    out: &Path,
    original: &Path,
    station: &Path,
    display: &Path,
    guard: &Path,
    expected: &str,
) -> Result<Vec<PathBuf>> {
    ensure!(sha(original)? == expected, "unsupported OEM launcher");
    check_release(station, display, guard)?;
    let mut files = vec![
        original.to_owned(),
        station.to_owned(),
        display.to_owned(),
        guard.to_owned(),
    ];
    let manifest = out.join("manifest");
    let mut hashes = String::new();
    for (file, name) in files.iter().zip(FILES) {
        hashes.push_str(&format!("{}  {name}\n", sha(file)?));
    }
    fs::write(&manifest, hashes)?;
    let launcher = out.join("launcher");
    let stock = fs::read_to_string(original)?;
    let text = template("appliance-start.sh.in")?
        .replace("@WIFI@", &template("appliance-wifi.sh")?)
        .replace(
            "@STOCK@",
            stock.strip_prefix("#!/bin/sh\n").unwrap_or(&stock),
        )
        .replace("@ORIGINAL@", expected)
        .replace("@MANIFEST@", &sha(&manifest)?);
    fs::write(&launcher, text)?;
    syntax(&launcher)?;
    syntax(guard)?;
    files.extend([manifest, launcher]);
    Ok(files)
}
fn make_switch(out: &Path, stage: &str, old_manifest: &str, old_launcher: &str) -> Result<PathBuf> {
    let text = template("appliance-upgrade.sh.in")?
        .replace("@STAGE@", stage)
        .replace("@ORIGINAL@", ORIGINAL)
        .replace("@OLD_MANIFEST@", old_manifest)
        .replace("@OLD_LAUNCHER@", old_launcher)
        .replace("@NEW_MANIFEST@", &sha(out.join("manifest"))?)
        .replace("@NEW_LAUNCHER@", &sha(out.join("launcher"))?)
        .replace("@PANEL@", "");
    let hook = out.join("switch");
    fs::write(&hook, text)?;
    syntax(&hook)?;
    Ok(hook)
}
fn preflight(space: u64) -> String {
    format!(
        r###"
test ! -L {START}
test "$(sha256sum {START} | awk '{{print $1}}')" = {ORIGINAL}
test "$(sha256sum /data/bin/SnowApp | awk '{{print $1}}')" = 11a35e073b2fb13d459743d0f57c51d21dabcea45d47e2111430dac215fe9598
test "$(sha256sum /data/bin/watchdog.sh | awk '{{print $1}}')" = 07b61bb67ff58a97e0f92de5b8bf0a94ca106e27ba3afa50f322817b8896dad7
test ! -e {BOOT}
test ! -e {ROOT} && test ! -L {ROOT} || exit 1
test ! -e {CONTROL}
test -f /data/etc/serial_flag
test -f /data/etc/adb_flag
test -f /data/etc/arm_passed.txt
test -f {HISTORY}
test ! -L {BASE}
ls -ldn {BASE} | awk '$1=="drwx------" && $3==0 {{ok=1}} END{{exit !ok}}'
grep -q '^/dev/rknand_data /data ext4 rw,' /proc/mounts
grep -qx pm25_enabled=false /data/etc/setting.ini
grep -qx co2_type=2 /data/etc/setting.ini
test ! -e {MQTT}
test ! -L {MQTT}
grep -Eq '^(Charging|Full)$' /sys/class/power_supply/battery/status
test "$(cat /sys/class/power_supply/battery/capacity)" -ge 50
df -k /data | awk 'NR==2 {{ok=($4>{space})}} END{{exit !ok}}'
"###
    )
}
fn size(files: &[PathBuf]) -> Result<u64> {
    files
        .iter()
        .try_fold(0, |sum, p| Ok(sum + fs::metadata(p)?.len()))
}
fn prepare(out: &Path, remote: &str) -> Result<Vec<PathBuf>> {
    let original = out.join("original");
    adb(&["pull", remote, path(&original)?])?;
    let guard = out.join("appliance-guard.sh");
    fs::write(&guard, template("appliance-guard.sh")?)?;
    generate(out, &original, &station(), &display(), &guard)
}
fn stage(arm: bool) -> Result<()> {
    let out = tempfile::tempdir()?;
    let files = prepare(out.path(), START)?;
    let needed = 12288 + size(&files)?.div_ceil(1024);
    checked(preflight(needed))?;
    if !arm {
        println!("PASS ARM bundle, startup syntax, OEM hashes, power and storage (read-only)");
        return Ok(());
    }
    let temp = checked(preflight(needed) + &format!("mktemp -d {BASE}/.stage.XXXXXX"))?;
    check_tmp(&temp, &format!("{BASE}/.stage."))?;
    let armed = arm_staged(&files, &temp);
    // After a successful arm the directory has become {ROOT}, so this is a no-op.
    let cleanup = checked(format!(
        "if test -d {temp} && test ! -L {temp}; then rm -rf {temp}; fi"
    ));
    settle(
        armed,
        cleanup,
        &format!("Remove {temp} on the CGS1 by hand."),
    )?;
    println!("Only the next boot is armed. No reboot requested.");
    Ok(())
}
fn arm_staged(files: &[PathBuf], temp: &str) -> Result<()> {
    println!("upload {temp}");
    push(files, &format!("{temp}/"))?;
    let mut verify = String::new();
    for (p, name) in files.iter().zip(FILES) {
        verify.push_str(&format!(
            "test \"$(sha256sum {name} | awk '{{print $1}}')\" = {}\n",
            sha(p)?
        ));
    }
    println!(
        "{}",
        checked(
            preflight(12288)
                + &format!(
                    r###"
cd {temp}
chmod 700 local-air air-display launcher original
chmod 600 appliance-guard.sh manifest
{verify}
sha256sum -c manifest
sh -n launcher
sh -n appliance-guard.sh
cmp -s original {START}
ln launcher pending
sync
mv {temp} {ROOT}
cd {ROOT}
cmp -s original {START}
mv pending {START}
sync
echo TRIAL_ARMED
"###
                )
        )?
    );
    Ok(())
}
pub fn session() -> Result<String> {
    let work = checked(format!("cat {CONTROL}/session"))?;
    check_tmp(&work, "/tmp/air-station.").context("invalid appliance session")?;
    Ok(work)
}
fn status() -> Result<()> {
    let boot = releases::boot_status();
    println!(
        "{}",
        checked(format!(
            r###"
{boot}
# The intended boot release may differ from both the base and the live RAM slot.
if test -n "$next_manifest" && test -f "$next_manifest" && test ! -L "$next_manifest"; then
    awk 'NF==2 && length($1)==64 && $1~/^[0-9a-f]+$/ {{
        if ($2=="air-display") {{panel=$1; panels++}}
        if ($2=="local-air") {{station=$1; stations++}}
    }} END {{
        if (panels==1 && stations==1)
            print "next-panel=" substr(panel,1,8), "next-station=" substr(station,1,8)
    }}' "$next_manifest"
fi
if test -f {ROOT}/keep; then echo keep=yes; else echo keep=no; fi
if test -e {CONTROL}/returned; then echo session=returned
elif test -e {CONTROL}/ready; then echo session=ready
elif test -d {CONTROL}; then echo session=starting
else echo session=inactive; fi
"###
        ))?
    );
    if checked(format!(
        "if test -f {CONTROL}/ready && test ! -f {CONTROL}/result; then echo RUN; fi"
    ))? == "RUN"
    {
        let work = session()?;
        println!(
            "{}",
            checked(format!(
                r###"
cd {work}
test ! -L pair.health && test ! -L panel.health || exit 1
if report=$(cat pair.health panel.health 2>/dev/null) && test -f pair.health; then
    printf '%s\n' "$report"
    if test -f panel.version && test ! -L panel.version && test -f {ROOT}/manifest; then
        # Report the confirmed slot and declared build IDs, as on the LCD.
        # Full on-disk verification remains a separate operation.
        awk -v slots={ROOT}/panels '
          FILENAME=="/proc/mounts" && $2==slots && $3=="tmpfs" {{ram=1}}
          FILENAME=="panel.version" {{panel=$1}}
          length($1)==64 && $1~/^[0-9a-f]+$/ {{
            if ($2=="local-air") station=$1
            if ($2=="air-display") base=$1
          }}
          END {{
            slot=(panel=="base" ? "base" : (ram ? "ram" : "trial"))
            if (panel=="base") panel=base
            if (station && length(panel)==64 && panel~/^[0-9a-f]+$/)
                print "air-display=" substr(panel,1,8), "local-air=" substr(station,1,8), "slot=" slot
          }}' /proc/mounts {ROOT}/manifest panel.version
    fi
elif test ! -e pair.health; then
    echo pair=pending
else
    exit 1
fi
"###
            ))?
        );
    }
    Ok(())
}
pub fn panel_version(work: &str) -> Result<String> {
    let version = checked(format!(
        "if test -f {work}/panel.version; then cat {work}/panel.version; fi"
    ))?;
    ensure!(
        version.is_empty() || version == "base" || valid_digest(&version),
        "invalid active display version"
    );
    Ok(version)
}
pub fn panel_path(version: &str) -> Result<String> {
    if version.is_empty() || version == "base" {
        return Ok(format!("{ROOT}/air-display"));
    }
    ensure!(valid_digest(version), "invalid panel digest");
    Ok(format!("{ROOT}/panels/{version}/air-display"))
}
#[derive(Debug, PartialEq, Eq)]
pub struct Sample {
    pub pids: [u32; 3],
    pub cycle: u64,
    pub displayed: u64,
}
fn parse_sample(report: &str) -> Result<Sample> {
    let mut lines = report.lines();
    let parse = |v: &str| -> Result<u64> {
        ensure!(
            !v.is_empty() && !v.starts_with('0') && v.bytes().all(|c| c.is_ascii_digit()),
            "invalid progress report"
        );
        Ok(v.parse()?)
    };
    let mut fields = lines.next().context("missing process report")?.split(' ');
    let mut pids = [0; 3];
    for pid in &mut pids {
        *pid = parse(fields.next().context("missing pid")?)?.try_into()?;
    }
    ensure!(fields.next().is_none(), "unexpected process report");
    let (cycle, shown) = lines
        .next()
        .and_then(|s| s.strip_prefix("cycle="))
        .and_then(|s| s.split_once(" displayed="))
        .context("missing station progress")?;
    ensure!(lines.next().is_none(), "unexpected process report");
    Ok(Sample {
        pids,
        cycle: parse(cycle)?,
        displayed: parse(shown)?,
    })
}
pub fn live_sample(work: &str) -> Result<Sample> {
    let display = panel_path(&panel_version(work)?)?;
    parse_sample(&checked(format!(
        r###"
cd {ROOT}
test ! -e {CONTROL}/result
test ! -e {CONTROL}/returned
test -s {CONTROL}/ready
test ! -e {work}/return.request
test ! -e {work}/station.stop
test ! -e {work}/panel.stop
for name in SnowApp watchdog.sh miio_client miio_helper \
    miio.sh miio_client_helper_nomqtt.sh miio_client_hel miio_recv_line miio_send_line; do
    if pidof "$name" >/dev/null; then exit 1; fi
done
panel=$(pidof air-display)
test "$(readlink /proc/$panel/exe)" = {display}
parent=$(awk '{{print $4}}' /proc/$panel/stat)
test "$(readlink /proc/$parent/exe)" = {ROOT}/local-air
worker=
for pid in $(pidof local-air); do
    test "$pid" = "$parent" && continue
    test -z "$worker"
    test "$(awk '{{print $4}}' /proc/$pid/stat)" = "$parent"
    test "$(readlink /proc/$pid/exe)" = {ROOT}/local-air
    worker=$pid
done
test -n "$worker"
for pid in "$parent" "$panel" "$worker"; do
    test "$(readlink /proc/$pid/cwd)" = {work}
done
owns() {{
    for fd in /proc/"$1"/fd/*; do
        if test "$(readlink "$fd")" = "$2"; then return 0; fi
    done
    return 1
}}
owns "$worker" /dev/ttyS0
owns "$panel" /dev/input/event0
owns "$panel" /dev/input/event1
owns "$panel" /dev/dri/card0
./air-display --scanout | grep -Eq '^mode=Some\(\(720, 720\)\) framebuffer=Some'
echo "$parent $worker $panel"
cat {work}/pair.health
"###
    ))?)
}
pub fn mqtt_status(health: &Value) -> &'static str {
    if health["mqtt_profile_error"] == true {
        "profile error"
    } else if health["mqtt_profile_pending"] == true {
        "applying"
    } else if health["mqtt_source"] == "unavailable" {
        "unavailable"
    } else if health.get("mqtt") == Some(&Value::Null) {
        "off"
    } else {
        match health["mqtt"]["connected"].as_bool() {
            Some(true) => "connected",
            Some(false) => "disconnected",
            None => "unknown",
        }
    }
}
fn get(route: &str) -> Result<Value> {
    Ok(serde_json::from_str(&checked(format!(
        "curl --noproxy '*' -fsS -m 2 http://127.0.0.1:18787/{route}"
    ))?)?)
}
pub fn verify() -> Result<String> {
    verify_for(ORIGINAL)
}
fn verify_for(expected: &str) -> Result<String> {
    let work = session()?;
    let first = live_sample(&work)?;
    let version = panel_version(&work)?;
    if !version.is_empty() && version != "base" {
        ensure!(
            checked(format!("sha256sum {}", panel_path(&version)?))?
                .split_whitespace()
                .next()
                == Some(version.as_str()),
            "active display checksum mismatch"
        )
    }
    ensure!(
        checked(format!(
            r###"cd {ROOT}
sha256sum -c manifest
test "$(sha256sum original | awk '{{print $1}}')" = {expected}"###
        ))?
        .matches(": OK")
        .count()
            == 4,
        "invalid application manifest"
    );
    sleep(Duration::from_secs(7));
    let last = live_sample(&work)?;
    ensure!(
        first.pids == last.pids
            && last.cycle > first.cycle
            && last.displayed > first.displayed
            && last.displayed >= 20,
        "process changed or sampling/display stalled"
    );
    let health = get("health")?;
    let state = get("v1/state")?;
    ensure!(
        health["simulated"] == false
            && state["simulated"] == false
            && state["source"] == "direct"
            && health["polls"]
                .as_u64()
                .is_some_and(|n| (last.cycle..=last.cycle.saturating_add(4)).contains(&n)),
        "unexpected loopback source"
    );
    ensure!(
        state["clock_available"] != false,
        "station running without a date, cannot verify history yet"
    );
    let sensors = state["sensors"].as_object().context("missing sensors")?;
    ensure!(!sensors.is_empty(), "no sensors");
    for (window, n) in [("24h", 96), ("30d", 30)] {
        let series = get(&format!("v1/history/{window}"))?;
        ensure!(
            series["simulated"] == false
                && series["window"] == window
                && sensors.keys().all(|k| series["sensors"][k]
                    .as_array()
                    .is_some_and(|v| v.len() == n)),
            "invalid history window"
        );
    }
    let history: Value =
        serde_json::from_str(&checked(format!("{ROOT}/local-air --device-history"))?)?;
    ensure!(history["integrity"] == "ok", "invalid archive");
    println!(
        "PASS independent station, LCD, touch and history {} {} {}",
        last.cycle, last.displayed, history["quarters"]
    );
    let statuses: serde_json::Map<_, _> = sensors
        .iter()
        .map(|(k, v)| (k.clone(), v["status"].clone()))
        .collect();
    println!("Sensors {}", Value::Object(statuses));
    let wifi: Value = serde_json::from_str(&checked(format!("{ROOT}/local-air --wifi-status"))?)?;
    println!("Wi-Fi {wifi}\nMQTT {}", mqtt_status(&health));
    Ok(work)
}
fn keep_progress(work: &str) -> String {
    format!(
        r###"
read_pair() {{
    test -f {work}/pair.health && test ! -L {work}/pair.health || return 1
    awk -F '[= ]' '
        /^cycle=[1-9][0-9]* displayed=[1-9][0-9]*$/ {{worker=$2; panel=$4}}
        END {{
            if (NR == 1 && panel > 0 && worker >= panel && worker-panel <= 6)
                print worker, panel
        }}' {work}/pair.health
}}
set -- $(read_pair)
test "$#" = 2
first=$1
shown=$2
sleep 8
set -- $(read_pair)
test "$#" = 2
test "$1" -gt "$first"
test "$2" -gt "$shown"
test "$2" -ge 20
test ! -e {work}/panel.stop
test ! -e {work}/station.stop
test ! -e {work}/return.request
test ! -e {work}/shutdown.request
test -f {work}/shutdown.token
"###
    )
}
fn keep() -> Result<()> {
    let work = verify()?;
    let out = tempfile::tempdir()?;
    prepare(out.path(), &format!("{ROOT}/original"))?;
    let manifest_hash = sha(out.path().join("manifest"))?;
    let hook = out.path().join("launcher");
    let hook_hash = sha(&hook)?;
    let staged = checked(format!("cd {ROOT}\nmktemp ./promotion.XXXXXX"))?;
    let staged = staged.strip_prefix("./").unwrap_or(&staged).to_owned();
    check_tmp(&staged, "promotion.")?;
    let promoted = promote_launcher(&work, &hook, &staged, &manifest_hash, &hook_hash);
    // After a successful promotion the file has been renamed to launcher.
    let cleanup = checked(format!(
        "cd {ROOT}\nif test -f {staged} && test ! -L {staged}; then rm -f {staged}; fi"
    ));
    settle(
        promoted,
        cleanup,
        &format!("Remove {ROOT}/{staged} on the CGS1 by hand."),
    )
}
fn promote_launcher(
    work: &str,
    hook: &Path,
    staged: &str,
    manifest_hash: &str,
    hook_hash: &str,
) -> Result<()> {
    push(&[hook.to_owned()], &format!("{ROOT}/{staged}"))?;
    println!(
        "{}",
        checked(format!(
            r###"
cd {ROOT}
test ! -f keep
test ! -e {CONTROL}/result
test ! -e {CONTROL}/returned
test -s {CONTROL}/ready
test ! -e {work}/return.request
test "$(sha256sum original | awk '{{print $1}}')" = {ORIGINAL}
cmp -s original {START}
test "$(sha256sum manifest | awk '{{print $1}}')" = {manifest_hash}
sha256sum -c manifest
test "$(sha256sum {staged} | awk '{{print $1}}')" = {hook_hash}
chmod 700 {staged}
sh -n {staged}
test -f {work}/shutdown.token
{keep_progress}
test ! -e {CONTROL}/returned
cmp -s original {START}
test ! -e {CONTROL}/result
mv {staged} launcher
rm -f next.$$
ln launcher next.$$
: >keep
mv next.$$ {START}
sync
echo PERSISTENT
"###,
            keep_progress = keep_progress(work)
        ))?
    );
    Ok(())
}
fn restore() -> Result<()> {
    let signal = if checked(format!(
        "if test -f {CONTROL}/session && test ! -e {CONTROL}/returned; then echo RUN; fi"
    ))? == "RUN"
    {
        format!(": >{}/return.request", session()?)
    } else {
        String::new()
    };
    println!(
        "{}",
        checked(format!(
            r###"
cd {ROOT}
{pin_original}
if ! cmp -s original {START} && ! cmp -s launcher {START}; then
    armed=
    for s in {stages}; do if test {START} -ef "$s/switch"; then armed=yes; fi; done
    test -n "$armed"
fi
rm -f keep
rm -f restore.$$
cp -p original restore.$$
{pin_copy}
sync
mv -f restore.$$ {START}
sync
{pin_start}
{signal}
echo OEM_BOOT_RESTORED
"###,
            stages = releases::stages(),
            pin_original = pin("original", ORIGINAL),
            pin_copy = pin("restore.$$", ORIGINAL),
            pin_start = pin(START, ORIGINAL)
        ))?
    );
    Ok(())
}
pub fn run(action: &str) -> Result<()> {
    match action {
        "check" | "trial" => stage(action == "trial"),
        "status" => status(),
        "verify" => verify().map(drop),
        "keep" => keep(),
        "restore" => restore(),
        _ => bail!("unknown appliance action"),
    }
}
#[cfg(test)]
mod tests;
