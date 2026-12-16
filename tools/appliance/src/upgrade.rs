//! Paired release staging. Refresh disarms a pending panel before reclaiming its space.
use super::releases::{CURRENT, PREVIOUS};
use super::*;
const ARM: &str = "target/network-next/armv7-unknown-linux-musleabihf/release";

// Archived upgrade-03 bundles can only be inspected offline.
const OLD_LAUNCHER: &str = "379ee215a449476f4ed7214e4ce76b597f2eefee15c12f59250e89c154f8c208";
const OLD_MANIFEST: &str = "c5eb1ea2d2c14aab46f3f7863e835c4e4b6f5c272ef6a6f2fcd0701852189f8c";
// Only this archived release can use its historical guard and launcher.
const STAGED_LAUNCHER: &str = "7a91322c9f554c2ac818c5ec0c94f086816a40261992b341116abd7e4b33029d";
const STAGED_MANIFEST: &str = "bee143d1e2dc4582ead3de80c995df52cc34c14644bec52ef3c596834b594025";
const STAGED_SWITCH: &str = "6755a4d937de08420c4f731a9689bb60c61ed7974925616d4ceb80295e3d8191";
const SCRATCH: &str = "/tmp/pair-refresh";
pub fn destination() -> String {
    CURRENT.pair()
}
/// Read-only path for receipts and bundles created before the current base.
pub fn previous_destination() -> String {
    PREVIOUS.pair()
}
fn profile_probe() -> String {
    format!(
        r###"
p={MQTT}
test ! -L "$p" || exit 1
if test -e "$p"; then
    test -f "$p" || exit 1
    ls -lidn "$p" | awk '$2=="-rw-------" && $3==1 && $4==0 && $6>0 && $6<=4096 {{print $1; ok=1}} END{{exit !ok}}'
else echo absent; fi
"###
    )
}
pub(super) fn profile_identity() -> Result<String> {
    let token = checked(profile_probe())?;
    ensure!(
        token == "absent"
            || (!token.starts_with('0')
                && !token.is_empty()
                && token.bytes().all(|b| b.is_ascii_digit())),
        "invalid MQTT profile metadata"
    );
    Ok(token)
}
pub(super) fn profile_applied(health: &Value, token: &str) -> bool {
    let Some(revision) = health["mqtt_revision"].as_u64() else {
        return false;
    };
    health["simulated"] == false
        && health["mqtt_source"] == "profile"
        && health["mqtt_profile_error"] == false
        && health
            .get("mqtt_profile_pending")
            .is_none_or(|v| *v == false)
        && (token == "absent") == (revision == 0)
        && health
            .get("mqtt")
            .is_some_and(|link| link.is_null() || (revision > 0 && link["connected"].is_boolean()))
}
pub(super) fn profile_guard(token: &str) -> String {
    format!(
        r###"test "$({profile_probe})" = "{token}"
"###,
        profile_probe = profile_probe()
    )
}
pub(super) fn preflight(work: &str, space: u64) -> String {
    preflight_for(work, space, "launcher")
}
pub(super) fn preflight_for(work: &str, space: u64, boot: &str) -> String {
    promote::active(work)
        + &format!(
            r###"
test {boot} -ef {START}
ls -ldn {BASE} | awk '$1=="drwx------" && $3==0 {{ok=1}} END{{exit !ok}}'
test -x /usr/bin/flock
test -f /data/etc/serial_flag
test -f /data/etc/adb_flag
test -f /data/etc/arm_passed.txt
test -f {HISTORY}
test ! -e {BOOT}
grep -qx pm25_enabled=false /data/etc/setting.ini
grep -qx co2_type=2 /data/etc/setting.ini
grep -q '^/dev/rknand_data /data ext4 rw,' /proc/mounts
grep -Eq '^(Charging|Full)$' /sys/class/power_supply/battery/status
test "$(cat /sys/class/power_supply/battery/capacity)" -ge 50
df -k /data | awk 'NR==2 {{ok=($4>{space})}} END{{exit !ok}}'
{pin_io}
{pin_SnowApp}
{pin_watchdogsh}
"###,
            pin_io = pin(
                "/usr/bin/io",
                "c1c63f3c0d1aa31b6d144b55222b7eb8fdccd9986e675e1c34e737c6068c8bdd"
            ),
            pin_SnowApp = pin(
                "/data/bin/SnowApp",
                "11a35e073b2fb13d459743d0f57c51d21dabcea45d47e2111430dac215fe9598"
            ),
            pin_watchdogsh = pin(
                "/data/bin/watchdog.sh",
                "07b61bb67ff58a97e0f92de5b8bf0a94ca106e27ba3afa50f322817b8896dad7"
            )
        )
}

fn build(out: &Path, original: &Path, station: PathBuf, display: PathBuf) -> Result<()> {
    fs::create_dir(out)?;
    for (src, name) in [
        (original, "original"),
        (&station, "local-air"),
        (&display, "air-display"),
    ] {
        fs::copy(src, out.join(name))?;
    }
    fs::write(
        out.join("appliance-guard.sh"),
        template("appliance-guard.sh")?,
    )?;
    let files = generate(
        out,
        &out.join("original"),
        &out.join("local-air"),
        &out.join("air-display"),
        &out.join("appliance-guard.sh"),
    )?;
    make_switch(out, &destination(), CURRENT.manifest, CURRENT.launcher)?;
    println!(
        "Built {} manifest {} bytes {}",
        out.display(),
        sha(out.join("manifest"))?,
        size(&files)?
    );
    Ok(())
}
pub(super) struct Bundle {
    pub(super) files: [PathBuf; 6],
    pub(super) hook: PathBuf,
}
fn release(out: &Path, inspect: bool) -> Result<Bundle> {
    let files = FILES.map(|f| out.join(f));
    let [original, station, display, guard, manifest, launcher] = &files;
    let hook = out.join("switch");
    ensure!(
        files
            .iter()
            .chain([&hook])
            .all(|f| f.is_file() && !f.is_symlink()),
        "incomplete pair"
    );
    check_release(station, display, guard)?;
    for (file, markers) in [
        (
            station,
            [
                "--appliance-pm25-off",
                "panel.version",
                "wifi.pending",
                "indices",
            ],
        ),
        (
            display,
            [
                "LOCAL_AIR_PANEL_SHA256",
                "wifi.pending",
                "wifi.json",
                "indices",
            ],
        ),
    ] {
        let data = fs::read(file)?;
        ensure!(
            markers.iter().all(|m| contains(&data, m)),
            "incompatible collector and display"
        );
    }
    let previous = inspect
        && sha(manifest)? == STAGED_MANIFEST
        && sha(launcher)? == STAGED_LAUNCHER
        && sha(&hook)? == STAGED_SWITCH;
    ensure!(
        previous || sha(guard)? == digest(template("appliance-guard.sh")?.as_bytes()),
        "guard has changed since build"
    );
    let tmp = tempfile::tempdir()?;
    let dest = tmp.path();
    generate(dest, original, station, display, guard)?;
    if previous {
        let archived = dest.join("launcher");
        fs::copy(launcher, &archived)?;
        ensure!(
            sha(&archived)? == STAGED_LAUNCHER,
            "inconsistent release: launcher"
        );
        syntax(&archived)?;
    }
    for expected in [manifest, launcher] {
        ensure!(
            sha(expected)? == sha(dest.join(expected.file_name().unwrap()))?,
            "inconsistent release: {}",
            expected.display()
        );
    }
    validate_switch(dest, &hook, inspect)?;
    Ok(Bundle { files, hook })
}

pub(super) fn validate_switch(dest: &Path, hook: &Path, inspect: bool) -> Result<()> {
    let expected = sha(hook)?;
    let matches = |stage: &str, manifest: &str, launcher: &str| -> Result<bool> {
        Ok(sha(make_switch(dest, stage, manifest, launcher)?)? == expected)
    };
    if matches(&destination(), CURRENT.manifest, CURRENT.launcher)? {
        return Ok(());
    }
    if inspect {
        for base in [releases::BEFORE_PROMOTION, PREVIOUS] {
            if matches(&base.pair(), base.manifest, base.launcher)? {
                return Ok(());
            }
        }
        if matches(&format!("{UPDATES}/upgrade-03"), OLD_MANIFEST, OLD_LAUNCHER)? {
            return Ok(());
        }
    }
    bail!("inconsistent release: {}", hook.display())
}

impl Bundle {
    pub(super) fn staged(&self, stage: &str) -> Result<String> {
        let hook = &self.hook;
        let mut pins = String::new();
        for (file, name) in self.files.iter().zip(FILES) {
            pins += &pin(name, &sha(file)?);
        }
        Ok(format!(
            r###"
test -d {stage}
test ! -L {stage}
cd {stage}
test ! -e previous
test ! -L previous
test -d next
test ! -L next
test -z "$(find . -type l)"
test "$(find . | wc -l)" -eq 11
test -x switch
{pin_switch}
{pin_original}
sh -n switch
cd next
test -f keep
test -x air-display
test -x local-air
test -x launcher
{pins}
sha256sum -c manifest >/dev/null
sh -n launcher
sh -n appliance-guard.sh
"###,
            pin_switch = pin("switch", &sha(hook)?),
            pin_original = pin("original", ORIGINAL)
        ))
    }
}
pub(super) fn stage_lock() -> String {
    format!(
        r###"exec 8<{ROOT}/launcher
flock -n 8
"###
    )
}
pub(super) fn pending_preflight(work: &str, token: &str) -> String {
    let stage = destination();
    let boot = format!("{}/switch", promote::destination());
    stage_lock()
        + &preflight_for(work, 12544, &boot)
        + &profile_guard(token)
        + &format!(
            r###"
for d in {stage} {stage}.incoming {stage}.incoming.old; do
    test ! -e "$d"
    test ! -L "$d"
done
"###
        )
}
/// Shell lines removing a pair directory by its known file names.
fn remove_pair(dir: &str) -> String {
    let filenames = FILES.map(|name| format!("next/{name}")).join(" ");
    format!(
        r###"if test -d {dir} && test ! -L {dir}; then
    (cd {dir} && rm -f switch original next/keep {filenames} && if test -d next && test ! -L next; then rmdir next; fi) && rmdir {dir}
fi"###
    )
}
/// Copy a pair verified in RAM to flash and publish it as the stage. A failed
/// copy removes itself on the CGS1, even if USB is gone by then; any other
/// interruption leaves `{stage}.incoming`, reported by status and `cleanup`.
fn publish(
    work: &str,
    bundle: &Bundle,
    needed: u64,
    incoming: &str,
    replace: Option<(&promote::Replacement, &str)>,
) -> Result<()> {
    let stage = destination();
    let dest = format!("{stage}.incoming");
    if let Some((previous, _)) = replace {
        // The full pair has passed validation in RAM. Disarm the pending panel
        // before removing it. Its collector is a hard link to the running base.
        previous.retire(&dest, needed)?;
    }
    checked(
        preflight(work, needed)
            + &format!(
                r###"
test ! -e {stage}
test ! -L {stage}
test ! -e {dest}
test ! -L {dest}
mkdir -m 700 {dest}
trap '{remove}' 0
trap 'exit 1' 1 2 15
cp -Rp {incoming}/. {dest}/
sync
trap - 0
"###,
                remove = remove_pair(&dest)
            ),
    )?;
    let result = (|| -> Result<()> {
        checked(bundle.staged(&dest)?)?;
        let guard = replace.map_or(String::new(), |(_, token)| profile_guard(token));
        checked(
            stage_lock()
                + &preflight(work, 12288)
                + &guard
                + &format!(
                    r###"
test ! -e {stage}
test ! -L {stage}
mv {dest} {stage}
sync
"###
                ),
        )?;
        Ok(())
    })();
    if result.is_err() && checked(remove_pair(&dest)).is_err() {
        eprintln!("{dest} remains on /data, run appliance-upgrade cleanup once USB is back.");
    }
    result?;
    checked(bundle.staged(&stage)?)?;
    Ok(())
}
pub(super) fn upload(
    work: &str,
    bundle: &Bundle,
    needed: u64,
    replace: Option<(&promote::Replacement, &str)>,
) -> Result<()> {
    if replace.is_none() {
        let stage = destination();
        checked(
            preflight(work, needed)
                + &format!(
                    r###"test ! -e {stage}
test ! -L {stage}
"###
                ),
        )?;
    }
    // Receive into tmpfs: an unplugged cable or a reboot cannot leak flash space.
    let ram = usb::ram_check(size(&bundle.files)?.div_ceil(1024));
    let tmp = checked(format!("{ram}mktemp -d {SCRATCH}.XXXXXX"))?;
    check_tmp(&tmp, &format!("{SCRATCH}."))?;
    let result = (|| -> Result<()> {
        checked(format!("mkdir {tmp}/next"))?;
        push(&bundle.files, &format!("{tmp}/next/"))?;
        push(std::slice::from_ref(&bundle.hook), &format!("{tmp}/"))?;
        checked(format!(
            r###"
cd {tmp}
test -z "$(find . -type l)"
test "$(find . | wc -l)" -eq 9
cp next/original original
chmod 700 original switch next/original next/launcher next/local-air next/air-display
chmod 600 next/manifest next/appliance-guard.sh
: >next/keep
"###
        ))?;
        checked(bundle.staged(&tmp)?)?;
        publish(work, bundle, needed, &tmp, replace)
    })();
    if checked(remove_pair(&tmp)).is_err() {
        eprintln!("USB staging files in RAM will expire at reboot.");
    }
    result
}
pub fn run(
    action: &str,
    out: Option<PathBuf>,
    original: Option<PathBuf>,
    station: Option<PathBuf>,
    display: Option<PathBuf>,
    previous: Option<PathBuf>,
) -> Result<()> {
    ensure!(
        matches!(
            action,
            "build"
                | "inspect"
                | "check"
                | "stage"
                | "check-refresh"
                | "refresh"
                | "verify"
                | "arm"
                | "cancel"
                | "status"
                | "cleanup"
                | "prune"
                | "recover"
                | "pins"
        ),
        "unknown upgrade action"
    );
    let local = matches!(
        action,
        "status" | "cancel" | "cleanup" | "prune" | "recover" | "pins"
    );
    ensure!(out.is_some() || local, "--bundle is required");
    ensure!(
        (station.is_none() && display.is_none())
            || (action == "build" && station.is_some() && display.is_some()),
        "--station and --display must be specified together for build only"
    );
    if matches!(action, "refresh" | "check-refresh") {
        ensure!(
            previous
                .as_ref()
                .is_some_and(|p| p.is_file() && !p.is_symlink()),
            "refresh requires a regular --previous backup of the pending panel"
        );
    } else {
        ensure!(
            previous.is_none(),
            "--previous is only valid for check-refresh and refresh"
        );
    }
    let stage = destination();
    match action {
        "status" => return releases::stage_status(&stage),
        "cancel" => return releases::disarm("pair"),
        "cleanup" => return releases::cleanup(),
        "prune" => return releases::prune(),
        "recover" => return releases::recover(),
        "pins" => return releases::pins(),
        _ => {}
    }
    let out = out.unwrap_or_default();
    if action == "build" {
        let original = original.context("--original is required")?;
        ensure!(
            original.file_name().is_some_and(|s| s == "original"),
            "--original must point to a saved OEM original"
        );
        build(
            &out,
            &original,
            station.unwrap_or_else(|| root().join("station").join(ARM).join("local-air")),
            display.unwrap_or_else(|| root().join("panel").join(ARM).join("air-display")),
        )?;
        release(&out, false)?;
        return Ok(());
    }
    if action == "inspect" {
        let bundle = release(&out, true)?;
        println!("PASS local bundle {} no device access", sha(bundle.hook)?);
        return Ok(());
    }
    let token = profile_identity()?;
    let work = verify()?;
    let identity = live_sample(&work)?.pids;
    ensure!(
        !panel_version(&work)?.is_empty(),
        "expected panel slot support"
    );
    ensure!(
        profile_applied(&get("health")?, &token) && profile_identity()? == token,
        "MQTT profile changed, not applied or invalid"
    );
    let bundle = release(&out, false)?;
    if matches!(action, "stage" | "check" | "refresh" | "check-refresh") {
        let needed = 12544 + size(&bundle.files)?.div_ceil(1024);
        let backup;
        let replace = if let Some(panel) = previous {
            let armed = pending_preflight(&work, &token);
            checked(&armed)?;
            backup = tempfile::tempdir()?;
            let pending = promote::Replacement {
                armed,
                old: promote::prepare(backup.path(), &sha(&panel)?)?,
                size: fs::metadata(panel)?.len(),
            };
            checked(pending.replaceable(needed)?)?;
            println!(
                "Pending panel backup verified. Required {needed} KiB including reserve, reclaimable {} KiB",
                pending.size / 1024
            );
            Some(pending)
        } else {
            releases::check_capacity(&stage, needed)?;
            checked(
                preflight(&work, needed)
                    + &format!(
                        r###"test ! -e {stage}
test ! -L {stage}"###
                    ),
            )?;
            None
        };
        space_check()?;
        if matches!(action, "check" | "check-refresh") {
            println!("PASS known running build, storage, power, recovery and local ARM images");
            return Ok(());
        }
        upload(
            &work,
            &bundle,
            needed,
            replace.as_ref().map(|p| (p, token.as_str())),
        )?;
    }
    checked(preflight(&work, 12288) + &profile_guard(&token))?;
    checked(bundle.staged(&stage)?)?;
    ensure!(live_sample(&work)?.pids == identity, "station changed");
    if action == "arm" {
        checked(
            stage_lock()
                + &promote::active(&work)
                + &bundle.staged(&stage)?
                + &profile_guard(&token)
                + &format!(
                    r###"
test {ROOT}/launcher -ef {START}
test ! -e {CONTROL}/result
test ! -e {work}/return.request
test ! -e {work}/shutdown.request
cd ..
test ! -e pending
test ! -L pending
ln switch pending
mv -f pending {START}
sync
test {START} -ef switch
"###
                ),
        )?;
    }
    println!(
        "{action} verified {} no reboot requested",
        sha(bundle.hook)?
    );
    Ok(())
}
