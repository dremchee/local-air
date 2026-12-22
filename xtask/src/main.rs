use std::{
    env,
    process::{Command, ExitCode},
};

fn main() -> ExitCode {
    let root = env!("CARGO_MANIFEST_DIR");
    let mut args = env::args().skip(1);
    let task = args.next();
    let mut command = match task.as_deref() {
        Some(task @ ("check" | "test")) => {
            let mut command = Command::new("cargo");
            command.arg(task).args(["--locked", "--offline"]);
            match args.next() {
                Some(package) => {
                    command.args(["-p", &package]);
                }
                None => {}
            }
            if task == "test" {
                // Covers library and binary unit tests as well as tests/.
                // An explicit --lib fails for packages with only a binary.
                command.arg("--tests");
            }
            command.args(args);
            command
        }
        Some("ci" | "arm-check") => {
            let mut command = Command::new("sh");
            command.arg("tools/check.sh");
            command.arg(if task.as_deref() == Some("ci") {
                "host"
            } else {
                "arm"
            });
            command.args(args);
            command
        }
        _ => {
            eprintln!(
                "Usage: cargo xtask check [PACKAGE] | test [PACKAGE] [FILTER] | ci [screen|rest] | arm-check"
            );
            return ExitCode::from(2);
        }
    };
    match command
        .current_dir(std::path::Path::new(root).parent().unwrap())
        .status()
    {
        Ok(status) => ExitCode::from(status.code().unwrap_or(1) as u8),
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
