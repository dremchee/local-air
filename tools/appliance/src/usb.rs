//! USB installation for a known CGS1. Only start.sh is replaced outside our directory.
use super::*;
pub(super) mod recovery;
mod web;
use rustix::fs::{open, openat, Mode, OFlags};
use std::{
    io::{Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt},
    sync::OnceLock,
};
pub use web::prepare_web;

pub(super) static SERIAL: OnceLock<String> = OnceLock::new();
pub(super) const STOCK: &str = "c38d532b44f02922aa850c247f0ddd227265c7873a35a20e9ac71ac21b9627e6";
pub(super) const FACTORY_APP: &str =
    "a39016531620a874668ee322f0e976f48e47943742c54c8a7291b9e830c91abb";
const DASHBOARD_APP: &str = "11a35e073b2fb13d459743d0f57c51d21dabcea45d47e2111430dac215fe9598";
pub(super) const WATCHDOG: &str =
    "07b61bb67ff58a97e0f92de5b8bf0a94ca106e27ba3afa50f322817b8896dad7";
const RESERVE: u64 = 12544;

fn startup_for(app: &str) -> Result<&'static str> {
    match app {
        FACTORY_APP => Ok(STOCK),
        DASHBOARD_APP => Ok(ORIGINAL),
        _ => bail!("unsupported SnowApp"),
    }
}

fn profile(start: &str, app: &str) -> Result<&'static str> {
    let expected = startup_for(app)?;
    ensure!(
        start == expected,
        "unsupported startup or an installation is already armed. Check status"
    );
    Ok(expected)
}

fn select() -> Result<PathBuf> {
    let serial = adb(&["get-serialno"]).context("connect one CGS1 by USB and check adb devices")?;
    ensure!(
        (4..=128).contains(&serial.len())
            && serial != "unknown"
            && serial
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
            && serial.bytes().any(|b| b != b'0'),
        "invalid USB serial"
    );
    let id = digest(serial.as_bytes());
    SERIAL
        .set(serial)
        .map_err(|_| anyhow::anyhow!("USB device already selected"))?;
    let home = PathBuf::from(std::env::var_os("HOME").context("missing home directory")?);
    ensure!(home.is_absolute(), "invalid home directory");
    Ok(home.join("Qingping Backups").join(format!("CGS1-{id}")))
}

fn private_dir(dir: &Path) -> Result<()> {
    if !dir.try_exists()? {
        fs::DirBuilder::new().mode(0o700).create(dir)?;
    }
    check_directory(&dir.symlink_metadata()?, dir)
}

fn check_directory(m: &fs::Metadata, dir: &Path) -> Result<()> {
    ensure!(
        m.is_dir() && m.mode() & 0o077 == 0 && m.uid() == rustix::process::geteuid().as_raw(),
        "expected a private backup folder: {}",
        dir.display()
    );
    Ok(())
}

fn read_startup(file: fs::File) -> Result<Vec<u8>> {
    const LIMIT: u64 = 1024 * 1024;
    let m = file.metadata()?;
    ensure!(
        m.is_file() && m.len() <= LIMIT,
        "invalid startup file or size"
    );
    let mut bytes = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 == m.len(),
        "startup file changed during read"
    );
    Ok(bytes)
}

fn read_flags() -> OFlags {
    OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::NOCTTY | OFlags::CLOEXEC
}

pub(super) fn startup(path: &Path) -> Result<Vec<u8>> {
    read_startup(open(path, read_flags(), Mode::empty())?.into())
}

fn saved(dir: &Path, expected: &str) -> Result<Vec<u8>> {
    // Resolve each component relative to the directory we actually checked.
    let parent = dir.parent().context("backup parent")?;
    let flags = read_flags() | OFlags::DIRECTORY;
    let root = fs::File::from(open(parent, flags, Mode::empty())?);
    check_directory(&root.metadata()?, parent)?;
    let name = dir.file_name().context("backup directory")?;
    let folder = fs::File::from(openat(&root, name, flags, Mode::empty())?);
    check_directory(&folder.metadata()?, dir)?;
    let file = fs::File::from(
        openat(&folder, "start.sh", read_flags(), Mode::empty())
            .context("missing or unsafe original startup backup on this computer")?,
    );
    let m = file.metadata()?;
    ensure!(
        m.nlink() == 1 && m.mode() & 0o077 == 0 && m.uid() == rustix::process::geteuid().as_raw(),
        "unsafe backup permissions or links"
    );
    let bytes = read_startup(file)?;
    ensure!(
        digest(&bytes) == expected,
        "invalid backup, refusing to overwrite or restore it"
    );
    Ok(bytes)
}

/// Write a new private file on this computer and never replace an existing one.
pub(super) fn save(dir: &Path, name: &str, bytes: &[u8]) -> Result<()> {
    private_dir(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    tmp.persist_noclobber(dir.join(name))?;
    fs::File::open(dir)?.sync_all()?;
    Ok(())
}

fn import_backup(dir: &Path, download: &Path, expected: &str) -> Result<()> {
    // select() constructs the destination from the connected USB serial.
    // Never derive a destination or a trusted checksum from the download.
    let id = dir
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_prefix("CGS1-"))
        .filter(|id| valid_digest(id))
        .context("invalid device backup folder")?;
    let name = format!("cgs1-start-{id}.sh");
    ensure!(
        download.file_name() == Some(std::ffi::OsStr::new(&name)),
        "expected {name} for the connected CGS1"
    );
    backup(dir, download, expected)
}

pub(super) fn backup(dir: &Path, original: &Path, expected: &str) -> Result<()> {
    // Verify the supplied bytes even if a matching backup already exists.
    let bytes = startup(original)?;
    ensure!(digest(&bytes) == expected, "startup checksum mismatch");
    let parent = dir.parent().context("backup path")?;
    private_dir(parent)?;
    private_dir(dir)?;
    if !dir.join("start.sh").try_exists()? {
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        tmp.write_all(&bytes)?;
        tmp.as_file().sync_all()?;
        ensure!(sha(tmp.path())? == expected, "backup checksum mismatch");
        tmp.persist_noclobber(dir.join("start.sh"))?;
        for d in [dir, parent] {
            fs::File::open(d)?.sync_all()?;
        }
    }
    saved(dir, expected)?;
    println!("Verified USB backup {}", dir.join("start.sh").display());
    Ok(())
}

fn hardware() -> String {
    format!(
        r#"
test "$(id -u)" = 0
test ! -L {BASE}
test ! -L {ROOT}
test ! -L {START}
test -f /data/etc/arm_passed.txt
test -f /data/etc/adb_flag
grep -q '^/dev/rknand_data /data ext4 rw,' /proc/mounts
{watchdog}
sha256sum /data/bin/SnowApp | awk '{{print $1}}'
"#,
        watchdog = pin("/data/bin/watchdog.sh", WATCHDOG)
    )
}
/// OEM startup is active and no session of ours runs.
fn idle(expected: &str) -> String {
    let app = if expected == STOCK {
        FACTORY_APP
    } else {
        DASHBOARD_APP
    };
    format!(
        r#"
{start}
{snow}
test ! -e {CONTROL}
test ! -e {BOOT}
test ! -L {BOOT}
test -f /data/etc/serial_flag
test -f /usr/lib/fonts/Roboto-Regular.ttf
{CO2_CHECK}
grep -Eq '^(Charging|Full)$' /sys/class/power_supply/battery/status
test "$(cat /sys/class/power_supply/battery/capacity)" -ge 50
test ! -L {BASE}
test ! -L {ROOT}
if test -e {BASE}; then
    ls -ldn {BASE} | awk '$1=="drwx------" && $3==0 {{ok=1}} END{{exit !ok}}'
fi
"#,
        start = pin(START, expected),
        snow = pin("/data/bin/SnowApp", app)
    )
}
fn space(kib: impl std::fmt::Display) -> String {
    format!("df -k /data | awk 'NR==2 {{ok=($4>{kib})}} END{{exit !ok}}'\n")
}
fn ready(expected: &str, kib: impl std::fmt::Display) -> String {
    idle(expected) + &space(kib)
}

/// Where an update keeps the old programs until the new ones are in place.
const ASIDE: &str = ".usb-previous";
/// What an update manager that no longer starts the CGS1 can leave in `ota`.
const SLOTS: &str = "ready previous incoming trash .usb-next";

/// Remove the partial copies of an installation cut off by a power loss. The
/// trap of `publish` clears them in every other case. Run it after `idle`.
fn sweep() -> String {
    format!(
        r#"for p in {BASE}/.usb.??????; do
    if test -d "$p" && test ! -L "$p"; then
        (cd "$p" && rm -f {})
        rmdir "$p" || echo kept="$p"
    fi
done
"#,
        FILES.join(" ")
    )
}

/// Free what a new installation does not need, before its space is counted.
/// `result` and the key stay, so older releases remain refused.
fn reclaim(expected: &str) -> Result<()> {
    let kept = checked(format!(
        r#"{}{}if test -d {BASE}/ota && test ! -L {BASE}/ota; then
    cd {BASE}/ota
    rm -rf {SLOTS}
fi
"#,
        idle(expected),
        sweep()
    ))?;
    let aside = checked(format!(
        "{}test ! -L {BASE}/{ASIDE}\nif test -e {BASE}/{ASIDE}; then check_base {BASE}/{ASIDE} && drop_base {BASE}/{ASIDE} || echo kept={BASE}/{ASIDE}; fi",
        releases::base_remover()
    ))?;
    for line in kept.lines().chain(aside.lines()) {
        if let Some(path) = line.strip_prefix("kept=") {
            eprintln!("{path} has unexpected files and was kept for inspection.");
        }
    }
    Ok(())
}

/// The same count as after `reclaim`, without removing anything.
fn space_after_reclaim(kib: u64) -> String {
    let slots: String = SLOTS
        .split(' ')
        .map(|slot| format!(" {BASE}/ota/{slot}"))
        .collect();
    format!(
        r#"held=$(ls -lnR {BASE}/.usb.?????? {BASE}/{ASIDE}{slots} 2>/dev/null | awk '$1 ~ /^-/ {{s+=$5}} END{{print int(s/1024)}}')
df -k /data | awk -v held="$held" 'NR==2 {{ok=($4+held>{kib})}} END{{exit !ok}}'
"#
    )
}

fn pins(files: &[PathBuf]) -> Result<String> {
    let hashes = files.iter().map(sha).collect::<Result<Vec<_>>>()?;
    Ok(file_checks(hashes.iter().map(String::as_str)))
}

fn file_checks<'a>(hashes: impl Iterator<Item = &'a str>) -> String {
    let mut script = String::new();
    for (name, hash) in FILES.iter().zip(hashes) {
        script += &pin(name, hash);
    }
    script + "sha256sum -c manifest >/dev/null\nsh -n launcher\nsh -n appliance-guard.sh\n"
}

// A disconnected ADB client cannot clean up a partial push. Receive into
// tmpfs so even a lost connection and a subsequent reboot cannot leak NAND.
pub(super) fn ram_check(kib: impl std::fmt::Display) -> String {
    format!(
        r#"
awk '$2=="/tmp" && $3=="tmpfs" {{ok=1}} END{{exit !ok}}' /proc/mounts
df -k /tmp | awk 'NR==2 {{ok=($4>{kib})}} END{{exit !ok}}'
awk '$1=="MemFree:" {{ok=($2>{kib})}} END{{exit !ok}}' /proc/meminfo
"#
    )
}

pub(super) fn receive(files: &[PathBuf], commit: impl FnOnce(&str) -> Result<()>) -> Result<()> {
    const PREFIX: &str = "/tmp/air-usb.";
    let ram = ram_check(size(files)?.div_ceil(1024));
    let tmp = checked(format!("{ram}mktemp -d {PREFIX}XXXXXX"))?;
    check_tmp(&tmp, PREFIX)?;
    let result = push(files, &format!("{tmp}/")).and_then(|()| commit(&tmp));
    // Preserve the original transport error if USB is still disconnected.
    let cleanup = checked(format!(
        "if test -d {tmp} && test ! -L {tmp}; then cd {tmp}; rm -f {} start.sh public.key watch dispatcher; rmdir {tmp}; fi",
        FILES.join(" ")
    ));
    result?;
    if cleanup.is_err() {
        eprintln!("USB staging files in RAM will expire at reboot.");
    }
    Ok(())
}

fn history_check() -> String {
    format!(
        r#"
test ! -L {HISTORY}
if test -e {HISTORY}; then
    test -f {HISTORY}
    ls -ln {HISTORY} | awk '$2==1 {{ok=1}} END{{exit !ok}}'
fi
"#
    )
}
fn data_check(history_guard: &str) -> String {
    format!("{history_guard}test ! -L {MQTT}\nif test -e {MQTT}; then test -f {MQTT}; fi\n")
}
fn publish(check: &str, data: &str, tmp: &str, pins: &str) -> String {
    let names = FILES.join(" ");
    format!(
        r#"{check}
{data}
test ! -e {BASE}/{ASIDE}
if test ! -d {BASE}; then mkdir -m 700 {BASE}; fi
incoming=$(mktemp -d {BASE}/.usb.XXXXXX)
trap 'if test -d "$incoming"; then (cd "$incoming" && rm -f {names}); rmdir "$incoming"; fi; if test ! -e {ROOT} && test -d {BASE}/{ASIDE}; then mv {BASE}/{ASIDE} {ROOT}; fi' 0
trap 'exit 1' 1 2 15
cd {tmp}
cp {names} "$incoming/"
cd "$incoming"
{pins}
chmod 700 original launcher air-service air-display
chmod 600 manifest appliance-guard.sh
sync
if test -e {ROOT}; then test ! -e {ROOT}/keep; mv {ROOT} {BASE}/{ASIDE}; fi
test ! -e {ROOT}
test ! -L {ROOT}
mv "$incoming" {ROOT}
trap - 0
sync
"#
    )
}
fn arm(expected: &str, pins: &str, history_guard: &str) -> String {
    format!(
        r#"{}
cd {ROOT}
{pins}
test ! -e keep
test ! -L keep
{history_guard}
# A disconnect can leave an empty file or a schema without a board profile.
# Setup resumes provisioning and checks integrity before we change startup.
./air-service --setup-station >/dev/null
test -s {HISTORY}
cmp -s original {START}
rm -f pending.$$
ln launcher pending.$$
trap 'rm -f pending.$$' 0
mv -f pending.$$ {START}
trap - 0
sync
test launcher -ef {START}
"#,
        ready(expected, RESERVE)
    )
}
fn activate(work: &str, pins: &str) -> String {
    format!(
        r#"
cd {ROOT}
{pins}
if command -v flock >/dev/null; then
    exec 8<launcher
    flock -n 8
fi
test ! -e {work}/return.request
test ! -e keep
test ! -L keep
test -s {CONTROL}/ready
cmp -s original {START}
{progress}
test ! -e {CONTROL}/returned
test ! -e {CONTROL}/result
cmp -s original {START}
rm -f next.$$
ln launcher next.$$
trap 'rm -f next.$$; if ! test launcher -ef {START}; then rm -f keep; fi' 0
trap 'exit 1' 1 2 15
: >keep
mv -f next.$$ {START}
trap - 0
sync
test launcher -ef {START}
"#,
        progress = keep_progress(work)
    )
}

pub(super) fn stage(files: &[PathBuf], expected: &str, install: bool) -> Result<()> {
    let pins = pins(files)?;
    let history_guard = history_check();
    let existing = checked(format!("if test -d {ROOT}; then echo yes; fi"))? == "yes";
    // The same release is re-armed in place. A different one replaces the
    // installed files only while OEM startup is active and no session runs;
    // history and settings stay where they are.
    let same = existing
        && checked(format!(
            "cd {ROOT}\n{pins}test ! -e keep\ntest ! -L keep\n{history_guard}"
        ))
        .is_ok();
    let needed = RESERVE + if same { 0 } else { size(files)?.div_ceil(1024) };
    checked(idle(expected))
        .context("check power (USB, at least 50%), CO2 sensor and OEM startup")?;
    let data = data_check(&history_guard);
    if existing && !same {
        checked(format!(
            "test -d {ROOT}\ntest ! -e {ROOT}/keep\ntest ! -L {ROOT}/keep\n{data}"
        ))
        .context(
            "automatic startup is enabled or data is unexpected: run local-air rollback first",
        )?;
    } else if !existing {
        checked(format!("test ! -e {ROOT}\n{data}"))
            .context("unexpected existing data, refusing to install")?;
    }
    if install {
        // Leftovers of an interrupted attempt could block every retry.
        reclaim(expected)?;
        checked(space(needed))
    } else {
        checked(space_after_reclaim(needed))
    }
    .context("not enough free space in /data")?;
    if !same && !install {
        checked(ram_check(needed - RESERVE)).context("check free space in /tmp and RAM")?;
    }
    if !install {
        return Ok(());
    }
    if !same {
        checked(format!("test ! -e {BASE}/{ASIDE}"))
            .with_context(|| format!("{BASE}/{ASIDE} has unexpected files"))?;
        let check = ready(expected, needed);
        receive(files, |tmp| {
            checked(format!("cd {tmp}\n{pins}"))?;
            // Publish only a fully verified copy, on the same filesystem. A power
            // loss between the two renames leaves OEM startup and no base, which
            // the next install completes as a fresh one.
            checked(publish(&check, &data, tmp, &pins))?;
            Ok(())
        })?;
        reclaim(expected)?;
    }
    checked(arm(expected, &pins, &history_guard))?;
    println!(
        "Trial armed. Restart the CGS1 once. If the display and sensors work, run local-air keep."
    );
    Ok(())
}

fn keep(files: &[PathBuf], expected: &str) -> Result<()> {
    let work = verify_for(expected)?;
    confirm_trial(files, &work)?;
    println!("Automatic startup enabled.");
    Ok(())
}

pub(super) fn confirm_trial(files: &[PathBuf], work: &str) -> Result<()> {
    ensure!(panel_version(work)? == "base", "unexpected trial panel");
    checked(activate(work, &pins(files)?))?;
    Ok(())
}

fn boot_guard(expected: &str) -> Result<String> {
    // An existing development installation may have a verified panel promotion
    // pending. Never disarm an unidentified startup or a different updater.
    let promotion = promote::destination();
    let legacy = releases::PREVIOUS.panel();
    // profile() yields only STOCK or ORIGINAL: a stock install has no updater.
    if expected != STOCK {
        // A pair switch, or a panel switch with no session to check it
        // against (for example after the switch failed at boot), is identified
        // by its link alone.
        let mut stages = vec![releases::CURRENT.pair(), releases::PREVIOUS.pair()];
        if checked(format!(
            "if test -f {CONTROL}/session && test ! -e {CONTROL}/returned; then echo RUN; fi"
        ))? != "RUN"
        {
            stages.extend([promotion.clone(), legacy.clone()]);
        }
        let armed = checked(format!(
            "for s in {}; do if test {START} -ef \"$s/switch\"; then echo \"$s\"; fi; done",
            stages.join(" ")
        ))?;
        if let Some(stage) = stages.iter().find(|s| **s == armed) {
            // The switch never runs once OEM startup replaces the link.
            return Ok(format!(
                "test ! -L {START}\ntest ! -L {stage}\ntest ! -L {stage}/switch\ntest {START} -ef {stage}/switch\n"
            ));
        }
    }
    if expected != STOCK
        && checked(format!(
            "if test {START} -ef {promotion}/switch || test {START} -ef {legacy}/switch; then echo pending; fi"
        ))? == "pending"
    {
        return promote::pending_guard(&session()?);
    }
    Ok(format!(
        r#"
test ! -L {START}
test ! -L {ROOT}
test ! -L {BASE}
if test "$(sha256sum {START} | awk '{{print $1}}')" != {expected}; then
    if test {BASE}/ota/dispatcher -ef {START}; then
        test ! -L {BASE}/ota
        test ! -L {BASE}/ota/dispatcher
        {ota_original}
    else
        test -f {ROOT}/launcher
        test ! -L {ROOT}/launcher
        test {ROOT}/launcher -ef {START}
    fi
fi
"#,
        ota_original = pin(&format!("{BASE}/ota/original"), expected)
    ))
}

pub(super) fn rollback(dir: &Path, expected: &str) -> Result<()> {
    // ADB accepts a pathname. Stage the verified bytes in a private directory.
    let bytes = saved(dir, expected)?;
    let staging = tempfile::Builder::new()
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir()?;
    let file = staging.path().join("start.sh");
    fs::write(&file, bytes)?;
    let guard = boot_guard(expected)?;
    let signal = if checked(format!(
        "{guard}if test -f {CONTROL}/session && test ! -e {CONTROL}/returned; then echo RUN; fi"
    ))? == "RUN"
    {
        let work = session()?;
        format!("test ! -L {work}\ntest ! -L {work}/return.request\n: >{work}/return.request")
    } else {
        String::new()
    };
    receive(&[file], |tmp| {
        checked(format!(
            r#"{guard}
{verified}
sh -n {tmp}/start.sh
restore=$(mktemp /data/etc/init.d/.restore.XXXXXX)
trap 'rm -f "$restore"' 0
trap 'exit 1' 1 2 15
cp {tmp}/start.sh "$restore"
{copied}
chmod 700 "$restore"
sync
rm -f {ROOT}/keep
mv -f "$restore" {START}
trap - 0
sync
{installed}
{signal}
"#,
            verified = pin(&format!("{tmp}/start.sh"), expected),
            copied = pin("\"$restore\"", expected),
            installed = pin(START, expected)
        ))?;
        Ok(())
    })?;
    println!("Original startup restored and verified. Local history and settings retained.");
    Ok(())
}

pub fn run(action: &str, images: Option<(&[u8], &[u8])>, argument: Option<&Path>) -> Result<()> {
    ensure!(
        matches!(
            action,
            "check"
                | "info"
                | "install"
                | "status"
                | "backup"
                | "import-backup"
                | "keep"
                | "rollback"
                | "recovery-save"
                | "recovery-restore"
                | "ota-enable"
                | "ota-refresh"
                | "ota-undo"
        ),
        "unknown command, see local-air --help"
    );
    if matches!(action, "recovery-save" | "recovery-restore") {
        return recovery::run(&select()?, action == "recovery-restore");
    }
    if action == "status" {
        select()?;
        return status();
    }
    if matches!(action, "ota-refresh" | "ota-undo") {
        let dir = select()?;
        let expected = startup_for(&checked(hardware())?)?;
        // A return to the stock startup must stay possible from this computer.
        saved(&dir, expected)?;
        ensure!(
            argument.is_some() == (action == "ota-refresh"),
            "ota-refresh needs a public key"
        );
        return ota::replace(&dir, argument, expected);
    }
    if matches!(action, "backup" | "rollback" | "import-backup") {
        let dir = select()?;
        let app = checked(hardware())?;
        if action == "import-backup" {
            return import_backup(
                &dir,
                argument.context("missing startup file")?,
                startup_for(&app)?,
            );
        }
        if action == "rollback" {
            return rollback(&dir, startup_for(&app)?);
        }
        let tmp = tempfile::tempdir()?;
        let original = tmp.path().join("original");
        let source = checked(format!(
            "if test -f {ROOT}/original; then echo installed; fi"
        ))?;
        let src = if source == "installed" {
            format!("{ROOT}/original")
        } else {
            START.into()
        };
        adb(&["pull", &src, path(&original)?])?;
        let expected = profile(&digest(&startup(&original)?), &app)?;
        checked(boot_guard(expected)? + &pin(&src, expected))?;
        return backup(&dir, &original, expected);
    }
    let (station, display) = images.context("build the USB installer with make installer")?;
    let out = tempfile::tempdir()?;
    let here = out.path();
    let collector = here.join("air-service");
    let panel = here.join("air-display");
    let guard = here.join("appliance-guard.sh");
    fs::write(&collector, station)?;
    fs::write(&panel, display)?;
    fs::write(&guard, template("appliance-guard.sh")?)?;
    let release = check_release(&collector, &panel, &guard)?;
    println!(
        "air-service {} air-display {}",
        &release.hashes[0][..8],
        &release.hashes[1][..8]
    );
    if action == "info" {
        return Ok(());
    }
    let dir = select()?;
    let app = checked(hardware()).context("expected CGS1 4.1.8_0287 with USB ADB access")?;
    let original = here.join("original");
    let src = if matches!(action, "keep" | "ota-enable") {
        format!("{ROOT}/original")
    } else {
        START.into()
    };
    adb(&["pull", &src, path(&original)?])?;
    let expected = profile(&digest(&startup(&original)?), &app)?;
    let hashes = release.hashes.clone();
    let files = generate_for(here, &original, release, expected)?;
    if matches!(action, "keep" | "ota-enable") {
        saved(&dir, expected)?;
        if action == "ota-enable" {
            let manifest = sha(&files[4])?;
            let stock = String::from_utf8(startup(&original)?)?;
            return ota::provision(
                argument.context("missing public key")?,
                expected,
                &manifest,
                |key| {
                    let mut known = web::launchers(&stock, expected, &hashes, key)?;
                    known.push(sha(&files[5])?);
                    Ok(known)
                },
            );
        }
        return keep(&files, expected);
    }
    stage(&files, expected, false)?;
    if action == "check" {
        println!("Ready for one trial boot. Backup folder: {}", dir.display());
        return Ok(());
    }
    backup(&dir, &original, expected)?;
    stage(&files, expected, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_matching_firmware_pairs() {
        assert_eq!(profile(STOCK, FACTORY_APP).unwrap(), STOCK);
        assert_eq!(profile(ORIGINAL, DASHBOARD_APP).unwrap(), ORIGINAL);
        for (start, app) in [
            (STOCK, DASHBOARD_APP),
            (ORIGINAL, FACTORY_APP),
            ("", FACTORY_APP),
            (STOCK, ""),
        ] {
            assert!(profile(start, app).is_err());
        }
    }
    #[test]
    fn browser_import_checks_serial_and_bytes_and_never_replaces_a_backup() -> Result<()> {
        use std::os::unix::fs::symlink;
        let tmp = tempfile::tempdir()?;
        let id = digest(b"test-usb-1");
        let dir = tmp.path().join("backups").join(format!("CGS1-{id}"));
        let file = tmp.path().join(format!("cgs1-start-{id}.sh"));
        let other = tmp
            .path()
            .join(format!("cgs1-start-{}.sh", digest(b"test-usb-2")));
        let oem = b"original startup";
        let hash = digest(oem);
        fs::write(&other, oem)?;
        assert!(import_backup(&dir, &other, &hash).is_err());
        symlink(&other, &file)?;
        assert!(import_backup(&dir, &file, &hash).is_err());
        fs::remove_file(&file)?;
        fs::write(&file, oem)?;
        assert!(import_backup(&dir, &file, STOCK).is_err());
        assert!(!dir.exists());

        import_backup(&dir, &file, &hash)?;
        let dest = dir.join("start.sh");
        let meta = dest.metadata()?;
        assert_eq!(meta.mode() & 0o077, 0);
        assert_eq!(saved(&dir, &hash)?, oem);
        import_backup(&dir, &file, &hash)?;
        fs::write(&file, "changed")?;
        assert!(import_backup(&dir, &file, &hash).is_err());
        assert!(import_backup(&dir, &file, &digest(b"changed")).is_err());
        assert_eq!(dest.metadata()?.ino(), meta.ino());
        assert_eq!(saved(&dir, &hash)?, oem);
        Ok(())
    }

    #[test]
    fn oversized_startup_is_not_a_valid_backup_even_if_its_digest_matches() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path().join("backups/one");
        let original = tmp.path().join("original");
        fs::write(&original, vec![b'x'; 1024 * 1024 + 1])?;
        assert!(backup(&dir, &original, &sha(&original)?).is_err());
        assert!(!dir.join("start.sh").exists());
        Ok(())
    }

    #[test]
    fn backup_is_private_immutable_and_device_specific() -> Result<()> {
        use std::os::unix::fs::symlink;
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path().join("backups/one");
        let source = tmp.path().join("source");
        fs::write(&source, "startup")?;
        let hash = sha(&source)?;
        backup(&dir, &source, &hash)?;
        let file = dir.join("start.sh");
        assert_eq!(saved(&dir, &hash)?, b"startup");
        let inode = fs::metadata(&file)?.ino();
        backup(&dir, &source, &hash)?;
        assert_eq!(inode, fs::metadata(&file)?.ino());
        assert!(saved(&tmp.path().join("backups/two"), &hash).is_err());
        assert!(backup(&dir, &source, &digest(b"other")).is_err());
        let alias = dir.join("alias");
        fs::hard_link(&file, &alias)?;
        assert!(saved(&dir, &hash).is_err());
        fs::remove_file(alias)?;
        fs::set_permissions(&file, fs::Permissions::from_mode(0o644))?;
        assert!(saved(&dir, &hash).is_err());
        fs::remove_file(&file)?;
        symlink(&source, &file)?;
        assert!(backup(&dir, &source, &hash).is_err());
        assert!(saved(&dir, &hash).is_err());
        Ok(())
    }
}
