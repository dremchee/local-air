#![forbid(unsafe_code)]
use anyhow::{bail, ensure, Context, Result};
use cgs1_appliance::{panel, promote, upgrade};
use std::{env, path::PathBuf};

const HELP: &str = "CGS1 USB administration (never reboots)
  appliance [status|verify|keep|restore]                            default: status
  appliance-panel [check|try|dev|base] [--display PATH]             default: check
  appliance-promote [status|check|stage|arm|cancel|check-refresh|refresh]
                    [--display PATH] [--previous PATH]              default: status
  appliance-upgrade ota-enable --public-key PATH                  raw 32-byte key
  appliance-upgrade [build|inspect|check|stage|check-refresh|refresh|verify|arm|cancel|status
                     |cleanup|prune|recover|pins]
                    [--bundle PATH] [--previous PATH] [--original PATH] [--station PATH --display PATH]
                                                                    default: status";
fn main() -> Result<()> {
    rustix::process::umask(rustix::fs::Mode::from_raw_mode(0o077));
    let mut args = env::args().skip(1);
    let tool = args.next().unwrap_or_else(|| "--help".into());
    let mut action = None;
    let mut key = None;
    let (mut display, mut previous, mut bundle, mut station, mut original) =
        (None, None, None, None, None);
    if tool == "--help" || tool == "-h" {
        println!("{HELP}");
        return Ok(());
    }
    while let Some(arg) = args.next() {
        if arg == "--help" || arg == "-h" {
            println!("{HELP}");
            return Ok(());
        }
        if !arg.starts_with('-') {
            ensure!(action.replace(arg).is_none(), "unexpected argument\n{HELP}");
            continue;
        }
        let (opt, attached) = arg
            .split_once('=')
            .map_or((arg.as_str(), None), |(o, v)| (o, Some(v.to_owned())));
        let field = match (tool.as_str(), opt) {
            ("appliance-panel" | "appliance-promote" | "appliance-upgrade", "--display") => {
                &mut display
            }
            ("appliance-promote" | "appliance-upgrade", "--previous") => &mut previous,
            ("appliance-upgrade", "--bundle") => &mut bundle,
            ("appliance-upgrade", "--public-key") => &mut key,
            ("appliance-upgrade", "--station") => &mut station,
            ("appliance-upgrade", "--original") => &mut original,
            _ => bail!("unknown option {opt}\n{HELP}"),
        };
        let value = attached
            .or_else(|| args.next().filter(|v| !v.starts_with('-')))
            .filter(|v| !v.is_empty())
            .with_context(|| format!("missing path for {opt}"))?;
        ensure!(
            field.replace(PathBuf::from(value)).is_none(),
            "duplicate option {opt}"
        );
    }
    let a = action.as_deref();
    if a == Some("ota-enable") && tool == "appliance-upgrade" {
        ensure!(
            [display, previous, bundle, station, original]
                .iter()
                .all(Option::is_none),
            "ota-enable takes only --public-key"
        );
        return cgs1_appliance::ota::enable(&key.context("missing --public-key")?);
    }
    ensure!(key.is_none(), "--public-key requires ota-enable");
    match tool.as_str() {
        "appliance" => cgs1_appliance::run(a.unwrap_or("status")),
        "appliance-panel" => panel::run(a.unwrap_or("check"), display),
        "appliance-promote" => promote::run(a.unwrap_or("status"), display, previous),
        "appliance-upgrade" => upgrade::run(
            a.unwrap_or("status"),
            bundle,
            original,
            station,
            display,
            previous,
        ),
        _ => bail!("unknown command {tool}\n{HELP}"),
    }
}
