//! CGS1 host-side diagnostics. All hardware checks must be explicitly selected.
mod compare;
mod guards;
mod mqtt;
mod process;
use anyhow::{bail, ensure, Result};
use std::{
    path::{Path, PathBuf},
    process::ExitCode,
};
fn station() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../station")
}

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let name = args.next().unwrap_or_default();
    match run(&name, args.collect()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{name}: {e:#}");
            ExitCode::from(if name == "compare-live" { 2 } else { 1 })
        }
    }
}

fn run(name: &str, args: Vec<String>) -> Result<()> {
    match name {
        "check-mqtt" | "check-offline" | "check-stream" | "ha-probe" => mqtt::run(name, args)?,
        "compare-live" => compare::print_report(args)?,
        "check-compare-live" => compare::regression()?,
        "__flock" => {
            rustix::fs::flock(std::io::stdin(), rustix::fs::FlockOperation::LockExclusive)?
        }
        "check-battery" | "check-shutdown" | "check-pm25-guard" | "check-display-return" => {
            ensure!(args.len() < 2, "expected at most one shell");
            guards::run(name, args.first().map(String::as_str))?;
        }
        _ => bail!("unknown diagnostic"),
    }
    Ok(())
}
