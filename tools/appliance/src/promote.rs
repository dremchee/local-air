//! Promote a verified trial, keeping an installed base bootable through replacement.
use super::*;
use releases::{Base, CURRENT, PREVIOUS};
type Files = [PathBuf; 3];
pub fn destination() -> String {
    CURRENT.panel()
}
pub fn previous_destination() -> String {
    PREVIOUS.panel()
}

/// Recheck the staged release without requiring the same temporary RAM panel.
/// The caller must compare both release identities with a prior verified trial.
pub fn verify_armed(work: &str) -> Result<()> {
    let stage = destination();
    checked(pending_guard(work)? + &format!("\ntest {START} -ef {stage}/switch\n"))?;
    Ok(())
}

/// Read-only check for a history snapshot taken after arming a panel switch.
pub fn verify_pending(work: &str, display: &Path) -> Result<()> {
    let version = sha(display)?;
    ensure!(
        panel_version(work)? == version,
        "running panel differs from local build"
    );
    let stage = destination();
    let guard = pending_guard(work)?;
    checked(
        guard
            + &format!("\ntest {START} -ef {stage}/switch\n")
            + &pin(&panel_path(&version)?, &version)
            + &pin(&format!("{stage}/next/air-display"), &version),
    )?;
    Ok(())
}
pub(super) fn replace_panel(body: &str, version: &str) -> Result<String> {
    ensure!(valid_digest(version), "select a confirmed trial first");
    let mut count = 0;
    let mut result = String::new();
    for line in body.split_inclusive('\n') {
        if line
            .trim_end_matches('\n')
            .strip_suffix("  air-display")
            .is_some_and(valid_digest)
        {
            result.push_str(version);
            result.push_str(&line[64..]);
            count += 1;
        } else {
            result.push_str(line);
        }
    }
    ensure!(count == 1 && result != body, "invalid or unchanged release");
    Ok(result)
}
pub(super) fn prepare(out: &Path, version: &str) -> Result<Files> {
    prepare_for(out, version, CURRENT)
}
fn prepare_for(out: &Path, version: &str, base: Base) -> Result<Files> {
    ensure!(valid_digest(version), "select a confirmed trial first");
    let manifest = out.join("manifest");
    let launcher = out.join("launcher");
    for (file, name, hash) in [
        (&manifest, "manifest", base.manifest),
        (&launcher, "launcher", base.launcher),
    ] {
        adb(&["pull", &format!("{ROOT}/{name}"), path(file)?])?;
        ensure!(sha(file)? == hash, "unsupported installed {name}");
    }
    let body = replace_panel(&fs::read_to_string(&manifest)?, version)?;
    let source = fs::read_to_string(&launcher)?;
    ensure!(
        source.matches(base.manifest).count() == 1,
        "invalid launcher"
    );
    fs::write(&manifest, body)?;
    fs::write(&launcher, source.replace(base.manifest, &sha(&manifest)?))?;
    let hook = make_switch(out, &base.panel(), base.manifest, base.launcher)?;
    syntax(&launcher)?;
    Ok([manifest, launcher, hook])
}
pub(super) fn active(work: &str) -> String {
    active_for(work, CURRENT)
}
fn active_for(work: &str, base: Base) -> String {
    active_pins(work, ORIGINAL, base.manifest, base.launcher)
}
pub(super) fn active_pins(work: &str, original: &str, manifest: &str, launcher: &str) -> String {
    format!(
        r###"
cd {ROOT}
test ! -L {BASE}
test ! -L {ROOT}
test ! -L {START}
test -f keep
test ! -L keep
test -s {CONTROL}/ready
test "$(cat {CONTROL}/session)" = {work}
test ! -e {CONTROL}/returned
test ! -e {CONTROL}/result
test -f {work}/shutdown.token
for f in return.request station.stop panel.stop panel.request shutdown.request shutdown.done shutdown.ready; do
    test ! -e {work}/$f
    test ! -L {work}/$f
done
{pin_original}
{pin_launcher}
{pin_manifest}
sha256sum -c manifest >/dev/null
"###,
        pin_original = pin("original", original),
        pin_launcher = pin("launcher", launcher),
        pin_manifest = pin("manifest", manifest)
    )
}
pub(super) fn current(work: &str, version: &str, pid: u32, boot: &str) -> Result<String> {
    let path = panel_path(version)?;
    Ok(active(work)
        + &format!(
            r###"
test {boot} -ef {START}
test "$(cat {work}/panel.version)" = {version}
test "$(pidof air-display)" = {pid}
test "$(readlink /proc/{pid}/exe)" = {path}
test /proc/{pid}/exe -ef {path}
test ! -L panels
test ! -L panels/{version}
{pin_panel}
ls -ln {path} | awk '$1=="-rwx------" && $2==1 && $3==0 {{ok=1}} END{{exit !ok}}'
test -f /data/etc/adb_flag
test -f /data/etc/arm_passed.txt
test -f {HISTORY}
test ! -e {BOOT}
grep -qx co2_type=2 /data/etc/setting.ini
grep -Eq '^(Charging|Full)$' /sys/class/power_supply/battery/status
test "$(cat /sys/class/power_supply/battery/capacity)" -ge 50
df -k /data | awk 'NR==2 {{ok=($4>12544)}} END{{exit !ok}}'
"###,
            pin_panel = pin(&path, version)
        ))
}
pub(super) fn validate(stage: &str, files: &Files, metadata: bool) -> Result<String> {
    let [manifest, launcher, hook] = files;
    let panel = if metadata {
        "test ! -e air-display"
    } else {
        "test -f air-display && test -x air-display || exit 1\nsha256sum -c manifest >/dev/null"
    };
    Ok(format!(
        r###"
cd {ROOT}
test -d {stage}
test ! -L {stage}
test -d {stage}/next
test ! -L {stage}/next
test ! -e {stage}/previous
test ! -L {stage}/previous
cd {stage}
test -z "$(find . -type l)"
test "$(find . | wc -l)" -eq {count}
{pin_switch}
{pin_original}
sh -n switch
cd next
test -f keep
test ! -s keep
test -x launcher
test -x air-service
test air-service -ef {ROOT}/air-service
cmp -s original {ROOT}/original
cmp -s appliance-guard.sh {ROOT}/appliance-guard.sh
{pin_manifest}
{pin_launcher}
{panel}
sh -n launcher
"###,
        count = if metadata { 10 } else { 11 },
        pin_switch = pin("switch", &sha(hook)?),
        pin_original = pin("original", ORIGINAL),
        pin_manifest = pin("manifest", &sha(manifest)?),
        pin_launcher = pin("launcher", &sha(launcher)?)
    ))
}
pub(super) fn pending_guard(work: &str) -> Result<String> {
    // Older, already armed promotions remain eligible for a guarded RAM reload
    // or USB rollback. Never stage a new release into an archived directory.
    let old = PREVIOUS.panel();
    let base = if checked(format!(
        "if test {START} -ef {old}/switch; then echo old; fi"
    ))? == "old"
    {
        PREVIOUS
    } else {
        CURRENT
    };
    let stage = base.panel();
    let linked = format!(
        r###"
test ! -L {START}
test ! -L {stage}
test ! -L {stage}/switch
test {START} -ef {stage}/switch
"###
    );
    let version = checked(
        active_for(work, base)
            + &linked
            + &format!(
                r###"
test ! -L {stage}/next
test -f {stage}/next/manifest
test ! -L {stage}/next/manifest
awk '$2=="air-display" {{print $1}}' {stage}/next/manifest
"###
            ),
    )?;
    let out = tempfile::tempdir()?;
    let files = prepare_for(out.path(), &version, base)?;
    checked(linked.clone() + &validate(&stage, &files, false)?)?;
    Ok(linked + &pin(&format!("{stage}/switch"), &sha(&files[2])?))
}
fn cleanup(tmp: &str) -> Result<()> {
    checked(format!(
        r###"
if test -d {tmp} && test ! -L {tmp}; then
    cd {tmp}
    rm -f launcher manifest original switch
    if test -d next && test ! -L next; then
        rm -f next/air-display next/launcher next/manifest next/original next/keep next/air-service next/appliance-guard.sh
        rmdir next
    fi
    rmdir {tmp}
fi
"###
    ))?;
    Ok(())
}
fn free_space(needed: u64) -> String {
    format!(
        r###"df -k . | awk 'NR==2 {{ok=($4>{needed})}} END{{exit !ok}}'
"###
    )
}
pub(super) struct Replacement {
    pub(super) armed: String,
    pub(super) old: Files,
    pub(super) size: u64,
}
impl Replacement {
    pub(super) fn replaceable(&self, needed: u64) -> Result<String> {
        let stage = destination();
        let size = self.size;
        Ok(validate(&stage, &self.old, false)?
            + &format!(
                r###"
test {START} -ef {stage}/switch
ls -ln air-display | awk '$2==1 && $5=={size} {{ok=1}} END{{exit !ok}}'
"###
            )
            + &free_space(needed.saturating_sub(size / 1024).max(12544)))
    }
    pub(super) fn retire(&self, tmp: &str, needed: u64) -> Result<()> {
        let stage = destination();
        let old = &self.old;
        checked(self.replaceable(needed)?)?;
        let retired = format!("{tmp}.old");
        // Disarm atomically before freeing space. Do not modify the linked launcher.
        checked(
            self.armed.clone()
                + &format!(
                    r###"
test ! -L {stage}
{pin_switch}
test ! -e {retired}
test ! -L {retired}
rm -f cancel.$$
ln launcher cancel.$$
mv -f cancel.$$ {START}
sync
test launcher -ef {START}
"###,
                    pin_switch = pin(&format!("{stage}/switch"), &sha(&old[2])?)
                ),
        )?;
        checked(
            validate(&stage, old, false)?
                + &format!(
                    r###"
test {ROOT}/launcher -ef {START}
test ! -L {START}
test ! -e {retired}
test ! -L {retired}
ls -ln air-display | awk '$2==1 {{ok=1}} END{{exit !ok}}'
mv {stage} {retired}
rm air-display
sync
"###
                ),
        )?;
        cleanup(&retired)
    }
}
pub(super) fn upload(
    files: &Files,
    live: &str,
    version: &str,
    needed: u64,
    replace: Option<&Replacement>,
) -> Result<()> {
    let stage = destination();
    let empty = format!(
        r###"test ! -e {stage}
test ! -L {stage}
"###
    );
    let setup = match replace {
        Some(r) => r.armed.clone(),
        None => live.to_owned() + &free_space(needed) + &empty,
    };
    let tmp = checked(setup + &format!("mktemp -d {stage}.XXXXXX"))?;
    check_tmp(&tmp, &format!("{stage}."))?;
    let result = (|| -> Result<()> {
        push(files, &format!("{tmp}/"))?;
        checked(format!(
            r###"
cd {tmp}
mkdir next
mv manifest launcher next/
cp -p {ROOT}/original original
cp -p original next/original
cp -p {ROOT}/appliance-guard.sh next/appliance-guard.sh
ln {ROOT}/air-service next/air-service
chmod 700 switch next/launcher
chmod 600 next/manifest
: >next/keep
"###
        ))?;
        if let Some(r) = replace {
            checked(validate(&tmp, files, true)?)?;
            r.retire(&tmp, needed)?;
        }
        checked(
            live.to_owned()
                + &free_space(needed)
                + &empty
                + &format!(
                    r###"
cp -p {ROOT}/panels/{version}/air-display {tmp}/next/air-display
chmod 700 {tmp}/next/air-display
"###
                ),
        )?;
        checked(validate(&tmp, files, false)?)?;
        checked(
            live.to_owned()
                + &empty
                + &format!(
                    r###"
mv {tmp} {stage}
sync
"###
                ),
        )?;
        Ok(())
    })();
    let leftover = format!("staging files left in {tmp} until reboot");
    settle(result, cleanup(&tmp).map(|()| String::new()), &leftover)
}
pub fn run(action: &str, file: Option<PathBuf>, previous: Option<PathBuf>) -> Result<()> {
    ensure!(
        matches!(
            action,
            "status" | "check" | "stage" | "arm" | "cancel" | "check-refresh" | "refresh"
        ),
        "unknown promotion action"
    );
    let refresh = matches!(action, "check-refresh" | "refresh");
    if refresh {
        ensure!(
            file.is_some()
                && previous
                    .as_ref()
                    .is_some_and(|p| p.is_file() && !p.is_symlink()),
            "refresh requires --display and a regular --previous backup"
        );
    } else {
        ensure!(
            previous.is_none(),
            "--previous is only valid for check-refresh and refresh"
        );
    }
    let display = file.unwrap_or_else(display);
    let stage = destination();
    if action == "status" {
        return releases::stage_status(&stage);
    }
    if action == "cancel" {
        return releases::disarm("panel");
    }
    let work = session()?;
    let version = panel_version(&work)?;
    ensure!(
        version == sha(&display)?,
        "confirmed trial must match the local ARM release"
    );
    let identity = live_sample(&work)?.pids;
    ensure!(
        verify()? == work && live_sample(&work)?.pids == identity,
        "station changed"
    );
    let live = current(&work, &version, identity[2], "launcher")?;
    let start = if refresh {
        current(&work, &version, identity[2], &format!("{stage}/switch"))?
    } else {
        live.clone()
    };
    checked(&start)?;
    let out = tempfile::tempdir()?;
    let files = prepare(out.path(), &version)?;
    let needed = 12544 + fs::metadata(&display)?.len().div_ceil(1024);
    if matches!(action, "check" | "stage") {
        releases::check_capacity(&stage, needed)?;
    }
    if action == "check" {
        println!("PASS trial {version} next manifest {}", sha(&files[0])?);
        return Ok(());
    }
    let mut replace = None;
    if let Some(old_panel) = previous {
        let digest = sha(&old_panel)?;
        ensure!(digest != version, "expected a different replacement panel");
        let backup = out.path().join("previous");
        fs::create_dir(&backup)?;
        let old = prepare(&backup, &digest)?;
        let r = Replacement {
            armed: start.clone(),
            old,
            size: fs::metadata(old_panel)?.len(),
        };
        checked(r.replaceable(needed)?)?;
        space_check()?;
        if action == "check-refresh" {
            println!(
                "PASS pending {digest} trial {version} next manifest {}",
                sha(&files[0])?
            );
            return Ok(());
        }
        replace = Some(r);
    } else {
        space_check()?;
    }
    checked(format!("{start}mkdir {work}/panel.lock"))?;
    let result = (|| -> Result<()> {
        if matches!(action, "stage" | "refresh") {
            upload(&files, &live, &version, needed, replace.as_ref())?;
        }
        checked(validate(&stage, &files, false)?)?;
        if refresh {
            checked(&live)?;
            ensure!(live_sample(&work)?.pids == identity, "station changed");
        }
        if action == "arm" {
            checked(
                live + &format!(
                    r###"
test ! -L {stage}
{pin_switch}
test ! -e {stage}/pending
test ! -L {stage}/pending
ln {stage}/switch {stage}/pending
mv -f {stage}/pending {START}
sync
test {START} -ef {stage}/switch
"###,
                    pin_switch = pin(&format!("{stage}/switch"), &sha(&files[2])?)
                ),
            )?;
        }
        println!("{action} verified {version} no reboot requested");
        Ok(())
    })();
    let cleanup = checked(format!("rmdir {work}/panel.lock"));
    let leftover = format!("remove {work}/panel.lock over USB before the next panel command");
    settle(result, cleanup, &leftover)
}
