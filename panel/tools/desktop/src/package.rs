//! The file an add-on is given away as, and putting its program on a monitor
//! over USB.
use crate::{project, usb};
use air_addon::wire::{self, Manifest};
use serde_json::{json, Value};
use std::{
    fs,
    io::{BufReader, ErrorKind},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

/// The CGS1: a program that needs no libraries of the monitor.
const TARGET: &str = "armv7-unknown-linux-musleabihf";
/// A small program that starts at all says hello at once.
const HELLO: Duration = Duration::from_secs(5);
/// A command on the monitor, with the time adb needs to start its server.
const SHELL: Duration = Duration::from_secs(10);
/// A file of a few megabytes takes seconds.
const PUSH: Duration = Duration::from_secs(60);
/// More than adb says about a file.
const REPLY: u64 = 256 * 1024;

type Outcome<T> = Result<T, String>;

/// Where the panel of the monitor looks for add-ons, each in a folder.
pub fn installed_dir() -> PathBuf {
    Path::new(device_paths::CONFIG).join("addons")
}

/// What a folder keeps of a name.
fn plain(name: &str) -> String {
    let id: String = name
        .chars()
        .map(|c| match c.is_ascii_alphanumeric() {
            true => c.to_ascii_lowercase(),
            false => '-',
        })
        .take(40)
        .collect();
    id.trim_matches('-').into()
}

fn summed(name: &str) -> String {
    let sum = name.bytes().fold(0x811c_9dc5_u32, |sum, byte| {
        (sum ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    });
    let id = format!("{}-{sum:08x}", plain(name));
    id.trim_start_matches('-').into()
}

/// The folder of an add-on on the monitor. An add-on of another name gets
/// another one, with settings and data of its own: a name that does not fit
/// into the folder is summed up at its end.
fn folder(name: &str) -> String {
    match plain(name) {
        id if id == name && !id.is_empty() => id,
        _ => summed(name),
    }
}

/// The folder the first version chose, when it is another one. `Clock 1` and
/// `clock-1` shared it.
fn former(name: &str) -> Option<String> {
    let id = plain(name);
    let lost = name.chars().any(|c| !c.is_ascii() && c.is_alphanumeric());
    (id != name && !id.is_empty() && !lost).then_some(id)
}

/// Whether the description of an installed add-on is of this name.
fn describes(said: &str, name: &str) -> bool {
    serde_json::from_str::<Value>(said).is_ok_and(|said| said["name"] == name)
}

/// A name that is safe to hand to the shell of the monitor.
pub fn is_folder(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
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

fn adb(args: &[&str], within: Duration) -> Outcome<String> {
    let mut command = Command::new(usb::program());
    let done =
        usb::output(command.arg("-d").args(args), within, REPLY).map_err(|e| match e.kind() {
            ErrorKind::TimedOut => "the monitor did not answer in time, check the cable".into(),
            _ => format!("adb: {e}"),
        })?;
    if !done.ok {
        let said = String::from_utf8_lossy(&done.err);
        return Err(format!("adb: {}", said.trim()));
    }
    Ok(String::from_utf8_lossy(&done.out).trim().to_owned())
}

/// Some adbd versions lose the exit status, so the monitor says it is done.
/// Returns what the command said before that.
fn shell(command: &str) -> Outcome<String> {
    let said = adb(&["shell", &format!("{command} && echo DONE")], SHELL)?;
    match said.strip_suffix("DONE") {
        Some(said) => Ok(said.into()),
        None => Err(format!("the monitor refused: {said}")),
    }
}

/// The folder for an add-on: the one it already has, else a new one.
fn place(all: &str, name: &str) -> Outcome<String> {
    if let Some(id) = former(name) {
        let file = format!("{all}/{id}/addon.json");
        let said = shell(&format!("if test -f {file}; then cat {file}; fi"))?;
        if describes(&said, name) {
            return Ok(id);
        }
    }
    Ok(folder(name))
}

/// The files of an upload until all of them are there.
const PROGRAM: &str = "addon.next";
const MANIFEST: &str = "manifest.next";

/// Remove what an interrupted upload left. A folder without a program is no
/// add-on, but it stays when it holds settings or data.
fn sweep(all: &str) -> String {
    format!(
        "for d in {all}/*; do \
         if test -d $d; then rm -f $d/{PROGRAM} $d/{MANIFEST}; \
         if ! test -f $d/addon; then rm -f $d/addon.json; rmdir $d 2>/dev/null; fi; \
         fi; done; true"
    )
}

/// Take the program and its description into use together.
fn accept(dir: &str) -> String {
    format!(
        "chmod 700 {dir}/{PROGRAM} && mv -f {dir}/{MANIFEST} {dir}/addon.json \
         && mv -f {dir}/{PROGRAM} {dir}/addon"
    )
}

/// Put the program on the monitor. The running panel starts it by itself.
pub fn upload(program: &Path, manifest: &Path) -> Outcome<()> {
    let described = fs::read(manifest).map_err(|e| e.to_string())?;
    let described: Value = serde_json::from_slice(&described).map_err(|e| e.to_string())?;
    let name = described["name"].as_str().unwrap_or_default();
    // An older panel would leave the files alone without a word.
    shell("grep -q air-addons-host /proc/$(pidof air-display)/exe")
        .map_err(|_| "update the panel of the monitor to run add-ons")?;
    let all = installed_dir();
    let all = all.to_string_lossy();
    // A pulled cable leaves its files until the next upload of any add-on.
    shell(&sweep(&all))?;
    let dir = format!("{all}/{}", place(&all, name)?);
    let sent = send(&dir, program, manifest);
    if sent.is_err() {
        // The monitor may still answer, as when its memory is full.
        let _ = shell(&sweep(&all));
    }
    sent
}

fn send(dir: &str, program: &Path, manifest: &Path) -> Outcome<()> {
    shell(&format!("mkdir -p {dir}"))?;
    // The adbd of the CGS1 cannot stat a path that does not exist yet, so the
    // files go into the folder under the names they have there.
    let staged = program.with_file_name("monitor");
    fs::create_dir_all(&staged).map_err(|e| e.to_string())?;
    for (from, name) in [(manifest, MANIFEST), (program, PROGRAM)] {
        let to = staged.join(name);
        fs::copy(from, &to).map_err(|e| e.to_string())?;
        let to = to.to_str().ok_or("the path is not UTF-8")?;
        adb(&["push", to, &format!("{dir}/")], PUSH)?;
    }
    shell(&accept(dir))?;
    Ok(())
}

/// Take an add-on off the monitor, with its settings and data.
pub fn remove(id: &str) -> Outcome<()> {
    if !is_folder(id) {
        return Err(format!("no add-on is called {id}"));
    }
    shell(&format!(
        "rm -rf {}/{id}",
        installed_dir().to_string_lossy()
    ))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_makes_a_folder_the_shell_takes() {
        assert_eq!(folder("my-add-on-2"), "my-add-on-2");
        assert!(folder("My Add-on 2!").starts_with("my-add-on-2-"));
        for name in ["Погода", "Clock Ω", "$(reboot)", "", "..", "a/b"] {
            assert!(is_folder(&folder(name)), "{name}: {}", folder(name));
        }
    }

    #[test]
    fn similar_names_get_folders_of_their_own() {
        let long = "a".repeat(40);
        let names = [
            "Clock 1",
            "clock-1",
            "clock 1",
            "clock-1-",
            "Погода",
            "Часы",
        ];
        let mut ids: Vec<_> = names.iter().map(|name| folder(name)).collect();
        ids.extend([folder(&long), folder(&format!("{long}b"))]);
        let all = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), all, "{ids:?}");
    }

    #[test]
    fn an_add_on_stays_in_the_folder_it_already_has() {
        assert_eq!(former("Clock 1").as_deref(), Some("clock-1"));
        // These have not moved.
        assert_eq!(former("clock-1"), None);
        assert_eq!(former("Погода"), None);
        let said = "{\r\n  \"name\": \"Clock 1\",\r\n  \"version\": \"0.1.0\"\r\n}\r\n";
        assert!(describes(said, "Clock 1"));
        // Another add-on, or nothing there.
        assert!(!describes(said, "Clock-1"));
        assert!(!describes("", "Clock 1"));
    }

    #[test]
    fn an_interrupted_upload_leaves_the_add_on_as_it_was() {
        let all = std::env::temp_dir().join(format!("local-air-upload-{}", std::process::id()));
        let _ = fs::remove_dir_all(&all);
        let write = |file: &str, text: &str| {
            let file = all.join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        };
        let read = |file: &str| fs::read_to_string(all.join(file)).ok();
        let sh = |script: String| {
            let mut sh = Command::new("sh");
            assert!(sh.arg("-c").arg(script).status().unwrap().success());
        };
        let at = all.to_str().unwrap();
        // Nothing is installed yet.
        sh(sweep(at));
        for file in ["clock/addon", "clock/addon.json", "clock/addon.data"] {
            write(file, "old");
        }
        write("clock/manifest.next", "new");
        write("clock/addon.next", "ne");
        write("first/manifest.next", "new");
        // The former order of an upload put the description first.
        write("former/addon.json", "new");
        write("former/addon.next", "ne");
        write("kept/addon.json", "new");
        write("kept/addon.data", "old");
        sh(sweep(at));
        for file in ["clock/addon", "clock/addon.json", "clock/addon.data"] {
            assert_eq!(read(file).as_deref(), Some("old"), "{file}");
        }
        assert_eq!(fs::read_dir(all.join("clock")).unwrap().count(), 3);
        assert!(!all.join("first").exists() && !all.join("former").exists());
        assert_eq!(read("kept/addon.json"), None);
        assert_eq!(read("kept/addon.data").as_deref(), Some("old"));

        write("clock/manifest.next", "new");
        write("clock/addon.next", "new");
        sh(accept(&format!("{at}/clock")));
        assert_eq!(read("clock/addon").as_deref(), Some("new"));
        assert_eq!(read("clock/addon.json").as_deref(), Some("new"));
        assert_eq!(fs::read_dir(all.join("clock")).unwrap().count(), 3);
        fs::remove_dir_all(&all).unwrap();
    }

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
