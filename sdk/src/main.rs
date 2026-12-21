//! `lair`, the command-line tool of the Local Air SDK. It creates CGS1
//! add-on projects, opens them in the simulator, checks them without the
//! firmware sources and installs them over the web panel. See `EXTENSIONS.md`.
mod check;
mod dev;
mod device;
mod files;
mod new;
mod pack;

use std::{
    path::{Path, PathBuf},
    process::ExitCode,
};

const USAGE: &str = "\
lair, the Local Air SDK tool

Usage:
  lair new DIR [--template basic|lua|rooms] [--id ID] [--name NAME]
  lair dev [DIR|FILE.lair]
  lair check [DIR|FILE.lair] [--json]
  lair pack [DIR] [--output FILE.lair]
  lair login ADDRESS
  lair install [DIR|FILE.lair] [--host ADDRESS] [--json]
  lair list [--host ADDRESS] [--json]
  lair remove NAME [--host ADDRESS]
  lair host
  lair logout
  lair help | --version

new    writes an add-on project into DIR, which must not exist or be empty.
       The id defaults to home.<folder name>. The lua template draws its
       own screen in code and runs only in the simulator for now.
dev    opens the project in DIR, the current folder by default, in the
       simulator and loads it again after every save. LAIR_SIMULATOR picks
       another simulator program.
check  checks the project in DIR, the current folder by default, like the
       panel does before it installs it. --json prints the panel's answer.
pack   checks the project in DIR, the current folder by default, and puts
       the files it uses into one archive, named ID-VERSION.lair in the
       current folder unless --output names another file. dev, check and
       install take the archive in place of a folder.
login  signs in to the web panel of the CGS1 at ADDRESS, such as
       192.168.1.20, and keeps the session in ~/.config/lair. The password
       is typed or taken from LAIR_PASSWORD.
install  checks DIR and installs it on the CGS1, replacing the installed
       version only when the panel accepts every file.
list   lists the installed add-ons and the ones that failed to load.
remove removes the add-on in folder NAME, as list shows it.
host   prints the address of the CGS1 that install would use.
logout ends the session. --host or LAIR_HOST picks another CGS1.
";

/// Why a command failed: bad arguments show the usage, other errors do not.
#[derive(Debug, PartialEq)]
enum Failure {
    Usage(String),
    Error(String),
}

impl From<String> for Failure {
    fn from(error: String) -> Self {
        Self::Usage(error)
    }
}

impl From<&str> for Failure {
    fn from(error: &str) -> Self {
        Self::Usage(error.into())
    }
}

/// An error of the work itself, not of the arguments.
fn failed(error: impl ToString) -> Failure {
    Failure::Error(error.to_string())
}

fn exit(ok: bool) -> ExitCode {
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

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

fn run(mut args: impl Iterator<Item = String>) -> Result<ExitCode, Failure> {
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
            new::write(template, &dir, &id, title).map_err(failed)?;
            // A new project must pass its own check.
            let result = check::check(&dir);
            if result.is_err() {
                eprint!("{}", check::text(&result));
                return Ok(ExitCode::FAILURE);
            }
            println!(
                "Created {id} in {}. Next: lair dev {}",
                dir.display(),
                dir.display()
            );
            Ok(ExitCode::SUCCESS)
        }
        Some("dev") => {
            let args = Args::parse(args, &[], &[])?;
            args.at_most(1)?;
            let dir = args.values.first().map_or(Path::new("."), Path::new);
            let exe = std::env::current_exe()
                .and_then(|exe| exe.canonicalize())
                .map_err(failed)?;
            let simulator =
                dev::simulator(std::env::var_os("LAIR_SIMULATOR"), &exe).map_err(failed)?;
            let source = pack::Source::open(dir).map_err(failed)?;
            Ok(exit(dev::run(&simulator, source.dir()).map_err(failed)?))
        }
        Some("check") => {
            let args = Args::parse(args, &[], &["json"])?;
            args.at_most(1)?;
            let dir = args.values.first().map_or(Path::new("."), Path::new);
            let source = pack::Source::open(dir).map_err(failed)?;
            let result = check::check(source.dir());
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
        Some("pack") => {
            let args = Args::parse(args, &["output"], &[])?;
            args.at_most(1)?;
            let dir = args.values.first().map_or(Path::new("."), Path::new);
            let output = args.option("output").map(PathBuf::from);
            if output.as_ref().is_some_and(|file| {
                !file
                    .extension()
                    .is_some_and(|end| end.eq_ignore_ascii_case("lair"))
            }) {
                return Err("--output needs a file name that ends in .lair".into());
            }
            let packed = match pack::pack(dir) {
                Ok(packed) => packed,
                Err(pack::Refused::Error(error)) => return Err(failed(error)),
                Err(pack::Refused::Problems(problems)) => {
                    eprint!("{}", check::text(&Err(problems)));
                    return Ok(ExitCode::FAILURE);
                }
            };
            let manifest = &packed.package.manifest;
            let output = output.unwrap_or_else(|| {
                PathBuf::from(format!("{}-{}.lair", manifest.id, manifest.version))
            });
            pack::write(&output, &packed.bytes).map_err(failed)?;
            println!(
                "Packed {} {} into {}: {} files, {:.1} KB.",
                manifest.id,
                manifest.version,
                output.display(),
                packed.files.len(),
                packed.bytes.len() as f64 / 1000.
            );
            if !packed.left_out.is_empty() {
                println!("Not used and left out: {}.", packed.left_out.join(", "));
            }
            Ok(ExitCode::SUCCESS)
        }
        Some("login") => {
            let args = Args::parse(args, &[], &[])?;
            args.at_most(1)?;
            let address = args.values.first().ok_or("lair login needs an address")?;
            device::login(address).map_err(failed)?;
            Ok(ExitCode::SUCCESS)
        }
        Some("host") => {
            Args::parse(args, &[], &[])?.at_most(0)?;
            println!("{}", device::signed_in().map_err(failed)?);
            Ok(ExitCode::SUCCESS)
        }
        Some("logout") => {
            Args::parse(args, &[], &[])?.at_most(0)?;
            device::logout().map_err(failed)?;
            Ok(ExitCode::SUCCESS)
        }
        Some("install") => {
            let args = Args::parse(args, &["host"], &["json"])?;
            args.at_most(1)?;
            let dir = args.values.first().map_or(Path::new("."), Path::new);
            let source = pack::Source::open(dir).map_err(failed)?;
            let dir = source.dir();
            if air_lua::runs(dir) {
                return Err(failed(
                    "the CGS1 does not run Lua add-ons yet. Open it with lair dev",
                ));
            }
            // Problems the schema check finds never leave the computer.
            let result = check::check(dir);
            if result.is_err() {
                if args.flag("json") {
                    println!("{}", check::report(&result));
                } else {
                    eprint!("{}", check::text(&result));
                }
                return Ok(ExitCode::FAILURE);
            }
            let reply = device::install(args.option("host"), dir).map_err(failed)?;
            let ok = reply["ok"] == true;
            if args.flag("json") {
                println!("{reply}");
            } else if ok {
                let manifest = result.map(|p| p.manifest).map_err(|_| failed("checked"))?;
                println!("Installed {} {}.", manifest.id, manifest.version);
            } else {
                eprintln!("The CGS1 kept the installed version:");
                for error in reply["errors"].as_array().into_iter().flatten() {
                    eprintln!("  {}", device::problem(error));
                }
            }
            Ok(exit(ok))
        }
        Some("list") => {
            let args = Args::parse(args, &["host"], &["json"])?;
            args.at_most(0)?;
            let list = device::list(args.option("host")).map_err(failed)?;
            if args.flag("json") {
                println!("{list}");
            } else {
                print!("{}", device::list_text(&list));
            }
            Ok(ExitCode::SUCCESS)
        }
        Some("remove") => {
            let args = Args::parse(args, &["host"], &[])?;
            args.at_most(1)?;
            let name = args.values.first().ok_or("lair remove needs a name")?;
            device::remove(args.option("host"), name).map_err(failed)?;
            println!("Removed {name}. Its setting values stay for a later installation.");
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
        Some(other) => Err(format!("unknown command {other}").into()),
    }
}

fn main() -> ExitCode {
    match run(std::env::args().skip(1)) {
        Ok(code) => code,
        Err(Failure::Usage(error)) => {
            eprintln!("lair: {error}\n\n{USAGE}");
            ExitCode::from(2)
        }
        Err(Failure::Error(error)) => {
            eprintln!("lair: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests;
