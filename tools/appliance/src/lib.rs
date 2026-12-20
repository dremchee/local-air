//! Host-side commands for CGS1 4.1.8_0287. Only signed browser plans request an automatic reboot.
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

mod bundle;
mod live;
pub mod ota;
pub mod panel;
pub mod promote;
mod releases;
mod trial;
use bundle::*;
use live::*;
pub use live::{live_sample, mqtt_status, panel_path, panel_version, session, verify, Sample};
use trial::*;
pub mod upgrade;
pub mod usb;
// Shared by the signed WebUSB plan, CLI installer and update preflights.
// A bus directory alone also exists on S8 boards.
const CO2_CHECK: &str = r#"scd=/sys/devices/2005e000.i2c/i2c-3/3-0061
case "$(grep '^co2_type=' /data/etc/setting.ini)" in
co2_type=2) test ! -e "$scd/scd30_co2" || exit 1;;
co2_type=1)
    test "$(cat "$scd/name")" = co2_scd30 || exit 1
    for a in set_interval triggle_measure ready_status read_data co2; do
        test -f "$scd/scd30_$a" && test ! -L "$scd/scd30_$a" || exit 1
    done;;
*) exit 1;;
esac"#;
pub const START: &str = "/data/etc/init.d/start.sh";
pub const CONTROL: &str = "/tmp/air-appliance";
pub const ORIGINAL: &str = "c5fb99932f7095604278fd0634f3597f3678cff841ae8433438164a3ffd69a70";
const STATION_ARM: &str = "armv7-unknown-linux-musleabihf/release/air-service";
const DISPLAY_ARM: &str = "armv7-unknown-linux-gnueabihf/release/air-display";
const FILES: [&str; 6] = [
    "original",
    "air-service",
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
    root().join("station").join("target").join(STATION_ARM)
}
fn display() -> PathBuf {
    root().join("panel").join("target").join(DISPLAY_ARM)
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
        "appliance-ota-common.sh",
        "appliance-ota-watch.sh.in",
        "appliance-ota.sh.in",
        "appliance-start.sh.in",
        "appliance-upgrade.sh.in",
        "restore-stock.sh",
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
    let mut command = Command::new("adb");
    if let Some(serial) = usb::SERIAL.get() {
        command.args(["-s", serial]);
    } else {
        command.arg("-d");
    }
    run_adb(
        command.args(args),
        args.first().context("missing ADB operation")?,
        seconds,
    )
}

// Only textual command output goes through this file. ADB transfers the
// images and SQLite archives directly to their destination paths.
const ADB_OUTPUT_LIMIT: u64 = 2 * 1024 * 1024;
fn run_adb(command: &mut Command, operation: &str, seconds: u64) -> Result<String> {
    use std::{
        io::{Read, Seek},
        process::Stdio,
    };
    let mut out = tempfile::tempfile()?;
    let mut child = command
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
        let timed_out = Instant::now() >= deadline;
        if timed_out || !out.metadata().is_ok_and(|m| m.len() <= ADB_OUTPUT_LIMIT) {
            let _ = child.kill();
            let _ = child.wait();
            if timed_out {
                bail!("ADB command timed out after {seconds}s");
            }
            bail!("invalid ADB output or more than 2 MiB");
        }
        sleep(Duration::from_millis(20));
    };
    out.rewind()?;
    let mut result = String::new();
    let size = out.take(ADB_OUTPUT_LIMIT + 1).read_to_string(&mut result)?;
    ensure!(size as u64 <= ADB_OUTPUT_LIMIT, "ADB output exceeds 2 MiB");
    let result = result.trim().replace("\r\n", "\n");
    // A failed device script prints which check stopped it; keep that text.
    ensure!(
        status.success(),
        "adb -d {operation} failed ({status}){}{result}",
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
    let mut input = fs::File::open(file).with_context(|| file.display().to_string())?;
    ensure!(
        input.metadata()?.is_file(),
        "expected a regular file: {}",
        file.display()
    );
    let mut hasher = Sha256::new();
    std::io::copy(&mut input, &mut hasher).with_context(|| file.display().to_string())?;
    Ok(format!("{:x}", hasher.finalize()))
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

pub fn run(action: &str) -> Result<()> {
    match action {
        "status" => status(),
        "verify" => verify().map(drop),
        "keep" => keep(),
        "restore" => restore(),
        _ => bail!("unknown appliance action"),
    }
}
#[cfg(test)]
mod tests;
