//! The file an add-on is given away as, and putting its program on a monitor
//! over USB.
use crate::{project, usb};
use air_addon::wire::{self, Manifest};
use serde_json::{json, Value};
use std::{
    fs,
    io::BufReader,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

/// The CGS1: a program that needs no libraries of the monitor.
const TARGET: &str = "armv7-unknown-linux-musleabihf";
/// A small program that starts at all says hello at once.
const HELLO: Duration = Duration::from_secs(5);

type Outcome<T> = Result<T, String>;

/// Where the panel of the monitor looks for the add-on.
pub fn installed_path() -> PathBuf {
    Path::new(device_paths::CONFIG).join("addon")
}

/// Build the project for the monitor and pack it into its folder.
pub fn pack(dir: &Path) -> Outcome<(PathBuf, PathBuf, PathBuf)> {
    // The program of this computer says what the add-on has.
    let manifest = hello(&project::build(dir, &[])?)?;
    let linker = format!("target.{TARGET}.linker=\"rust-lld\"");
    let program = project::build(
        dir,
        &[
            "--release",
            "--target",
            TARGET,
            "--config",
            &linker,
            "--config",
            "profile.release.strip=true",
            "--config",
            "profile.release.lto=true",
        ],
    )?;
    let name = dir.file_name().ok_or("the folder has no name")?;
    let package = dir.join(format!("{}.addon", name.to_string_lossy()));
    let stage = dir.join("target/package");
    let described = json!({
        "name": manifest.name,
        "version": version(dir)?,
        "protocol": wire::VERSION,
    });
    fs::create_dir_all(&stage)
        .and_then(|()| fs::copy(&program, stage.join("addon")))
        .and_then(|_| fs::write(stage.join("manifest.json"), format!("{described:#}\n")))
        .map_err(|e| format!("package: {e}"))?;
    run(Command::new("tar")
        // macOS would add its own files to the archive.
        .env("COPYFILE_DISABLE", "1")
        .arg("-czf")
        .arg(&package)
        .arg("-C")
        .arg(&stage)
        .args(["manifest.json", "addon"]))?;
    Ok((package, program, stage.join("manifest.json")))
}

/// Start the program as the panel does and read what it says about itself.
fn hello(program: &Path) -> Outcome<Manifest> {
    let mut child = Command::new(program)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("add-on: {e}"))?;
    let output = child.stdout.take().ok_or("add-on: no pipe")?;
    let reader = thread::spawn(move || wire::read_hello(&mut BufReader::new(output)));
    let end = Instant::now() + HELLO;
    while !reader.is_finished() && Instant::now() < end {
        thread::sleep(Duration::from_millis(10));
    }
    let _ = child.kill();
    let _ = child.wait();
    let hello = reader.join().map_err(|_| "add-on: no hello")?;
    hello
        .map(|(_, manifest)| manifest)
        .map_err(|e| format!("add-on: {e}"))
}

fn version(dir: &Path) -> Outcome<String> {
    let out = run(Command::new(project::cargo())
        .current_dir(dir)
        .env_remove("RUSTUP_TOOLCHAIN")
        .args(["metadata", "--no-deps", "--format-version=1"]))?;
    let data: Value = serde_json::from_slice(&out).map_err(|e| format!("cargo: {e}"))?;
    data["packages"][0]["version"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| "the project has no version".into())
}

fn run(command: &mut Command) -> Outcome<Vec<u8>> {
    let name = command.get_program().to_string_lossy().into_owned();
    let out = command
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("{name}: {e}"))?;
    if !out.status.success() {
        let said = String::from_utf8_lossy(&out.stderr);
        return Err(format!("{name}: {}", said.trim()));
    }
    Ok(out.stdout)
}

fn adb(args: &[&str]) -> Outcome<String> {
    let out = run(Command::new(usb::program()).arg("-d").args(args))?;
    Ok(String::from_utf8_lossy(&out).trim().to_owned())
}

/// Some adbd versions lose the exit status, so the monitor says it is done.
fn shell(command: &str) -> Outcome<()> {
    match adb(&["shell", &format!("{command} && echo DONE")])? {
        said if said.ends_with("DONE") => Ok(()),
        said => Err(format!("the monitor refused: {said}")),
    }
}

/// Put the program on the monitor. The running panel starts it by itself.
pub fn upload(program: &Path, manifest: &Path) -> Outcome<()> {
    let installed = installed_path();
    let installed = installed.to_string_lossy();
    // An older panel would leave the file alone without a word.
    shell(&format!(
        "grep -q air-addon-host /proc/$(pidof air-display)/exe"
    ))
    .map_err(|_| "the panel of the monitor cannot run add-ons yet")?;
    let next = format!("{installed}.next");
    let (dir, _) = installed
        .rsplit_once('/')
        .ok_or("the add-on has no folder on the monitor")?;
    // The adbd of the CGS1 cannot stat a path that does not exist yet, so the
    // files go into the folder under the names they have there.
    let staged = program.with_file_name("monitor");
    fs::create_dir_all(&staged).map_err(|e| e.to_string())?;
    // The first one says what it is, to tell it apart from the project here.
    for (from, name) in [
        (manifest, format!("{installed}.json")),
        (program, next.clone()),
    ] {
        let to = staged.join(name.rsplit('/').next().unwrap_or_default());
        fs::copy(from, &to).map_err(|e| e.to_string())?;
        let to = to.to_str().ok_or("the path is not UTF-8")?;
        adb(&["push", to, &format!("{dir}/")])?;
    }
    shell(&format!("chmod 700 {next} && mv {next} {installed}"))
}

/// Take the add-on off the monitor.
pub fn remove() -> Outcome<()> {
    let installed = installed_path();
    let installed = installed.to_string_lossy();
    shell(&format!(
        "rm -f {installed} {installed}.json {installed}.settings {installed}.data"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "builds LOCAL_AIR_ADDON for the monitor, which takes a minute"]
    fn a_project_packs_for_the_monitor() {
        let dir = PathBuf::from(std::env::var_os("LOCAL_AIR_ADDON").unwrap());
        let (file, program, manifest) = pack(&dir).unwrap();
        println!("{} {}", file.display(), fs::metadata(&file).unwrap().len());
        let size = fs::metadata(&program).unwrap().len();
        println!("{} {size}", program.display());
        println!("{}", fs::read_to_string(manifest).unwrap());
    }
}
