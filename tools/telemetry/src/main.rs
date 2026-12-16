//! Host-only diagnostics, history verification and one-shot boot trials.
#![forbid(unsafe_code)]
use anyhow::{bail, ensure, Context, Result};
use cgs1_appliance::{
    adb, adb_timeout, checked, checked_timeout, live_sample, panel_version, session, settle, sha,
    BASE, ORIGINAL, ROOT, START,
};
use serde_json::{json, Value};
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    thread::sleep,
    time::{Duration, Instant},
};

mod boot;
mod commands;
mod history;
mod logs;
mod measure;
mod metrics;

const STATION: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../station");
const USAGE: &str = "\
telemetry appliance-logs|appliance-metrics [--once]
telemetry measure-appliance [--seconds N]
telemetry measure-scanout (--trace FILE | --probe FILE) [--seconds N] [--save FILE]
telemetry appliance-history [--current | --before FILE --bundle DIR | --before-restart FILE [--display ARM_FILE | --refresh-promotion PREVIOUS_FILE] | --after FILE | --startup FILE] [--export-iso FILE]
telemetry boot-check DIR [--saved]
telemetry boot-trial [--panel] [--reboot] | --cleanup DIR
boot-trial rehearses via USB. Only --reboot arms a guarded boot and restarts the device.";

macro_rules! pattern {
    ($pat:literal) => {{
        static RE: std::sync::LazyLock<regex::Regex> =
            std::sync::LazyLock::new(|| regex::Regex::new($pat).unwrap());
        &*RE
    }};
}
pub(crate) use pattern;

fn text(path: &Path) -> Result<&str> {
    path.to_str().context("non-UTF-8 path")
}
fn read_json(path: impl AsRef<Path>) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}
fn create(path: impl AsRef<Path>) -> Result<File> {
    Ok(OpenOptions::new()
        .mode(0o600)
        .create_new(true)
        .write(true)
        .open(path)?)
}
fn private_directory() -> tempfile::Builder<'static, 'static> {
    let mut dir = tempfile::Builder::new();
    dir.permissions(fs::Permissions::from_mode(0o700));
    dir
}
fn mkdir(path: &Path) -> Result<()> {
    Ok(fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)?)
}
fn pin(path: &str, hash: &str) -> String {
    format!("test -f {path}\ntest ! -L {path}\ntest \"$(sha256sum {path} | awk '{{print $1}}')\" = {hash}\n")
}
fn fields(line: &str) -> Result<Value> {
    let mut v = json!({});
    for f in line.split_whitespace() {
        let (k, s) = f.split_once('=').context("invalid status record")?;
        v[k] = s.into();
    }
    Ok(v)
}
fn mark(key: &str, v: &Value) -> Result<i64> {
    v[key]
        .as_i64()
        .with_context(|| format!("expected integer {key}"))
}
fn number(v: &Value) -> Result<Option<f64>> {
    if v.is_null() {
        Ok(None)
    } else {
        Ok(Some(v.as_f64().context("invalid sample")?))
    }
}

struct Args(Vec<String>);
impl Args {
    fn flag(&mut self, k: &str) -> bool {
        if let Some(i) = self.0.iter().position(|s| s == k) {
            self.0.remove(i);
            true
        } else {
            false
        }
    }
    fn take(&mut self, k: &str) -> Result<Option<String>> {
        for (i, s) in self.0.iter().enumerate() {
            if s == k {
                ensure!(
                    self.0.get(i + 1).is_some_and(|s| !s.starts_with('-')),
                    "missing value for {k}"
                );
                self.0.remove(i);
                return Ok(Some(self.0.remove(i)));
            }
            if let Some(s) = s.strip_prefix(k).and_then(|s| s.strip_prefix('=')) {
                ensure!(!s.is_empty(), "empty {k}");
                let v = s.to_owned();
                self.0.remove(i);
                return Ok(Some(v));
            }
        }
        Ok(None)
    }
    fn path(&mut self, k: &str) -> Result<Option<PathBuf>> {
        Ok(self.take(k)?.map(PathBuf::from))
    }
    fn seconds(&mut self, default: u64) -> Result<u64> {
        Ok(self
            .take("--seconds")?
            .map(|n| n.parse())
            .transpose()?
            .unwrap_or(default))
    }
    fn done(self) -> Result<()> {
        ensure!(self.0.is_empty(), "unexpected argument\n{USAGE}");
        Ok(())
    }
}
fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let cmd = args.next().unwrap_or_default();
    let mut a = Args(args.collect());
    if ["", "--help", "-h"].contains(&cmd.as_str()) || a.flag("--help") || a.flag("-h") {
        println!("{USAGE}");
        return Ok(());
    }
    match cmd.as_str() {
        "appliance-logs" | "appliance-metrics" => {
            let once = a.flag("--once");
            a.done()?;
            if !logs::monitor(once, cmd == "appliance-metrics")? {
                std::process::exit(1)
            }
            Ok(())
        }
        "measure-appliance" => measure::process(a),
        "measure-scanout" => measure::scanout(a),
        "boot-check" => boot::check(a),
        "boot-trial" => boot::trial::run(a),
        "appliance-history" => history::run(a),
        _ => bail!("{USAGE}"),
    }
}
