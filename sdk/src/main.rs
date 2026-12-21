//! `lair`, the command-line tool of the Local Air SDK. It creates CGS1
//! add-on projects and checks them without the firmware sources. See
//! `EXTENSIONS.md`.
mod check;
mod dev;
mod new;

use std::{
    path::{Path, PathBuf},
    process::ExitCode,
};

const USAGE: &str = "\
lair, the Local Air SDK tool

Usage:
  lair new DIR [--template basic|rooms] [--id ID] [--name NAME]
  lair check [DIR] [--json]
  lair dev [DIR] [--port PORT]
  lair help | --version

new    writes an add-on project into DIR, which must not exist or be empty.
       The id defaults to home.<folder name>.
check  checks the project in DIR, the current folder by default, like the
       panel does before it installs it. --json prints the panel's answer.
dev    opens a page on 127.0.0.1, port 7720 by default, that draws the
       add-on in DIR as the panel does and redraws it when a file changes.
";

/// The arguments of a command: plain values and `--name value` options.
struct Args {
    values: Vec<String>,
    options: Vec<(String, Option<String>)>,
}

impl Args {
    /// Parse `args` with the options that take a value and the flags that
    /// do not. Anything else starting with `--` is refused.
    fn parse(
        args: impl Iterator<Item = String>,
        options: &[&str],
        flags: &[&str],
    ) -> Result<Self, String> {
        let mut values = Vec::new();
        let mut found = Vec::new();
        let mut args = args.peekable();
        while let Some(arg) = args.next() {
            if let Some(name) = arg.strip_prefix("--") {
                let value = if flags.contains(&name) {
                    None
                } else if options.contains(&name) {
                    Some(args.next().ok_or(format!("--{name} needs a value"))?)
                } else {
                    return Err(format!("unknown option --{name}"));
                };
                found.push((name.to_owned(), value));
            } else {
                values.push(arg);
            }
        }
        Ok(Self {
            values,
            options: found,
        })
    }

    fn option(&self, name: &str) -> Option<&str> {
        self.options
            .iter()
            .find(|(n, _)| n == name)
            .and_then(|(_, v)| v.as_deref())
    }

    fn flag(&self, name: &str) -> bool {
        self.options.iter().any(|(n, _)| n == name)
    }

    /// Refuse values beyond the first `values`.
    fn at_most(&self, values: usize) -> Result<(), String> {
        if self.values.len() > values {
            return Err(format!("unexpected argument {}", self.values[values]));
        }
        Ok(())
    }
}

fn run(mut args: impl Iterator<Item = String>) -> Result<ExitCode, String> {
    match args.next().as_deref() {
        Some("new") => {
            let args = Args::parse(args, &["template", "id", "name"], &[])?;
            args.at_most(1)?;
            let dir = PathBuf::from(args.values.first().ok_or("lair new needs a folder")?);
            let name = args.option("template").unwrap_or("basic");
            let template = new::template(name).ok_or(format!("no template {name}"))?;
            let id = args
                .option("id")
                .map_or_else(|| new::default_id(&dir), str::to_owned);
            let title = args.option("name").unwrap_or("My add-on");
            new::write(template, &dir, &id, title).map_err(|e| e.to_string())?;
            // A new project must pass its own check.
            let result = check::check(&dir);
            if result.is_err() {
                eprint!("{}", check::text(&result));
                return Ok(ExitCode::FAILURE);
            }
            println!(
                "Created {id} in {}. Next: lair check {}",
                dir.display(),
                dir.display()
            );
            Ok(ExitCode::SUCCESS)
        }
        Some("check") => {
            let args = Args::parse(args, &[], &["json"])?;
            args.at_most(1)?;
            let dir = args.values.first().map_or(Path::new("."), Path::new);
            let result = check::check(dir);
            if args.flag("json") {
                println!("{}", check::report(&result));
            } else if result.is_ok() {
                print!("{}", check::text(&result));
            } else {
                eprint!("{}", check::text(&result));
            }
            Ok(if result.is_ok() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            })
        }
        Some("dev") => {
            let args = Args::parse(args, &["port"], &[])?;
            args.at_most(1)?;
            let dir = args.values.first().map_or(Path::new("."), Path::new);
            let port = match args.option("port") {
                Some(port) => port.parse().map_err(|_| format!("bad port {port}"))?,
                None => 7720,
            };
            dev::run(dir, port)?;
            Ok(ExitCode::SUCCESS)
        }
        Some("--version") => {
            println!("lair {}", env!("CARGO_PKG_VERSION"));
            Ok(ExitCode::SUCCESS)
        }
        Some("help" | "--help" | "-h") | None => {
            print!("{USAGE}");
            Ok(ExitCode::SUCCESS)
        }
        Some(other) => Err(format!("unknown command {other}")),
    }
}

fn main() -> ExitCode {
    run(std::env::args().skip(1)).unwrap_or_else(|error| {
        eprintln!("lair: {error}\n\n{USAGE}");
        ExitCode::from(2)
    })
}

#[cfg(test)]
mod tests;
