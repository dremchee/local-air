//! Stage and select a panel without changing the next boot.
use super::*;

pub(super) fn release(file: &Path) -> Result<String> {
    let data = fs::read(file)?;
    device_paths::check_layout(&data).map_err(anyhow::Error::msg)?;
    ensure!(
        data.len() <= 16 * 1024 * 1024
            && data.starts_with(b"\x7fELF\x01\x01")
            && data.get(18..20) == Some(b"\x28\x00")
            && contains(&data, "--station-panel")
            && contains(&data, "LOCAL_AIR_PANEL_SHA256"),
        "rebuild air-display with station slot support for ARMv7"
    );
    Ok(digest(&data))
}
/// A panel-only change keeps the installed collector, which must read the
/// MQTT profile this panel writes.
fn same_profile_schema(file: &Path) -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let station = tmp.path().join("air-service");
    adb(&[
        "pull",
        &format!("{ROOT}/{}", installed_programs()?.service),
        path(&station)?,
    ])?;
    let (installed, panel) = (
        profile_schema(&fs::read(station)?)?,
        profile_schema(&fs::read(file)?)?,
    );
    ensure!(
        installed == panel,
        "panel uses MQTT profile schema {panel}, installed collector {installed}: upgrade the pair instead"
    );
    Ok(())
}
pub(super) fn guard(work: &str, previous: &str, boot: &str) -> String {
    format!(
        r###"
cd {ROOT}
test -f keep
{boot}
test -s {CONTROL}/ready
test "$(cat {CONTROL}/session)" = {work}
test ! -e {CONTROL}/result
test ! -e {CONTROL}/returned
test "$(cat {work}/panel.version)" = {previous}
test -f {work}/shutdown.token
for name in shutdown.request shutdown.done shutdown.ready station.stop panel.stop return.request panel.request; do
    test ! -e {work}/$name
    test ! -L {work}/$name
done
"###
    )
}
/// The next boot belongs to the OTA dispatcher, the installed pair is the
/// committed one, and no update is pending or on trial.
pub(super) fn ota_guard() -> String {
    format!(
        r###"
test ! -L {BASE}/ota
test ! -L {START}
test ! -L {BASE}/ota/dispatcher
test {START} -ef {BASE}/ota/dispatcher
cmp -s original {BASE}/ota/original
test ! -L {BASE}/ota/active
test "$(sha256sum manifest | awk '{{print $1}}')" = "$(cat {BASE}/ota/active)"
for name in install trial; do
    test ! -e {BASE}/ota/$name
    test ! -L {BASE}/ota/$name
done"###
    )
}
fn ram_mount() -> String {
    format!(
        r###"awk -v path={ROOT}/panels '$2==path {{
        if ($1!="air-panel-dev" || $3!="tmpfs") exit 1
        found=1
    }} END {{if (!found) exit 1}}' /proc/mounts"###
    )
}
pub(super) fn prepare_ram(prefix: &str, previous: &str, size_kib: u64) -> Result<()> {
    checked(
        prefix.to_owned()
            + &format!(
                r###"
sha256sum -c manifest >/dev/null
awk '$1=="MemFree:" {{free=$2}} END {{
    if (free <= {size_kib}) {{
        print "insufficient panel RAM: " free+0 " KiB free, need more than {size_kib} KiB including reserve"
        exit 1
    }}
}}' /proc/meminfo
test ! -L panels
mkdir -p panels
ls -ldn panels | awk '$1=="drwx------" && $3==0 {{ok=1}} END{{exit !ok}}'
if ! {ram_mount}; then
    test {previous} = base
    test -z "$(ls -A panels)"
    awk -v path={ROOT}/panels '$2==path {{exit 1}}' /proc/mounts
    mount -t tmpfs -o size=24m,mode=0700,nosuid,nodev air-panel-dev {ROOT}/panels
fi
{ram_mount}
"###,
                size_kib = 24576 + size_kib,
                ram_mount = ram_mount()
            ),
    )?;
    Ok(())
}
pub(super) fn upload(guard: &str, version: &str, display: &Path, ram: bool) -> Result<()> {
    let target = panel_path(version)?;
    let name = target.rsplit_once('/').unwrap().1;
    let mut prefix = guard.to_owned();
    if ram {
        prefix += &ram_mount();
        prefix.push('\n');
    }
    if checked(format!("{prefix}if test -e {target}; then echo EXISTS; fi"))? == "EXISTS" {
        ensure!(
            checked(format!("{prefix}sha256sum {target}"))?
                .split_whitespace()
                .next()
                == Some(version),
            "existing panel slot damaged"
        );
        return Ok(());
    }
    let needed = if ram { 0 } else { 12288 } + fs::metadata(display)?.len().div_ceil(1024);
    let volume = if ram { "panels" } else { "/data" };
    let tmp = checked(
        prefix.clone()
            + &format!(
                r###"
df -k {volume} | awk 'NR==2 {{ok=($4>{needed})}} END{{exit !ok}}'
test ! -L panels
mkdir -p panels
ls -ldn panels | awk '$1=="drwx------" && $3==0 {{ok=1}} END{{exit !ok}}'
mktemp -d {ROOT}/panels/.stage.XXXXXX
"###
            ),
    )?;
    check_tmp(&tmp, &format!("{ROOT}/panels/.stage."))?;
    let result = (|| -> Result<()> {
        // The firmware's ADB sync service needs an existing destination directory.
        let local = tempfile::tempdir()?;
        let staged = local.path().join(name);
        fs::copy(display, &staged)?;
        ensure!(
            release(&staged)? == version,
            "local panel changed during upload"
        );
        push(&[staged], &format!("{tmp}/"))?;
        checked(
            prefix
                + &format!(
                    r###"
test ! -e panels/{version}
test ! -L panels/{version}
chmod 700 {tmp}/{name}
test "$(sha256sum {tmp}/{name} | awk '{{print $1}}')" = {version}
mv {tmp} panels/{version}
"###
                ),
        )?;
        Ok(())
    })();
    let cleanup = checked(format!(
        "if test -d {tmp}; then rm -f {tmp}/{name}; rmdir {tmp}; fi"
    ));
    settle(
        result,
        cleanup,
        &format!("panel upload left in {tmp} until reboot"),
    )
}
pub(super) fn advancing(before: &Sample, after: &Sample) -> bool {
    after.pids[..2] == before.pids[..2]
        && after.pids[2] != before.pids[2]
        && after.cycle > before.cycle
        && after.displayed > before.displayed
}
fn switch(prefix: &str, work: &str, previous: &str, target: &str, dev: bool) -> Result<()> {
    let before = live_sample(work)?;
    let [parent, worker, panel] = before.pids;
    checked(
        prefix.to_owned()
            + &format!(
                r###"
test "$(pidof air-display)" = {panel}
test "$(readlink /proc/{panel}/exe)" = {panel_path}
test "$(awk '{{print $4}}' /proc/{worker}/stat)" = {parent}
test "$(awk '{{print $4}}' /proc/{panel}/stat)" = {parent}
cd {work}
echo {target} >panel.upload
chmod 600 panel.upload
mv panel.upload panel.request
"###,
                panel_path = panel_path(previous)?
            ),
    )?;
    let end = Instant::now() + Duration::from_secs(42);
    while Instant::now() < end {
        sleep(Duration::from_secs(1));
        if panel_version(work)? == target {
            let after = live_sample(work)?;
            ensure!(
                advancing(&before, &after),
                "unexpected process replacement or stalled station"
            );
            let active = if dev { session()? } else { verify()? };
            ensure!(
                active == work
                    && live_sample(work)?.pids == after.pids
                    && panel_version(work)? == target,
                "station or panel changed during verification"
            );
            println!("PASS panel {target} station unchanged {worker}");
            return Ok(());
        }
    }
    bail!("new panel not confirmed, inspect status before retrying")
}
pub fn run(action: &str, file: Option<PathBuf>) -> Result<()> {
    ensure!(
        matches!(action, "dev" | "base" | "try" | "check"),
        "unknown panel action"
    );
    ensure!(
        action != "base" || file.is_none(),
        "--display is only valid with check, try or dev"
    );
    let display = file.unwrap_or_else(display);
    let work = session()?;
    let previous = panel_version(&work)?;
    if action == "check" {
        live_sample(&work)?;
        println!(
            "active {}",
            if previous.is_empty() {
                "base (no reload protocol)"
            } else {
                &previous
            }
        );
        println!("ARM release {}", release(&display)?);
        same_profile_schema(&display)?;
        return Ok(());
    }
    ensure!(
        !previous.is_empty(),
        "running supervisor has no confirmed reload support, device untouched"
    );
    let mut target = if action == "base" {
        "base".to_owned()
    } else {
        same_profile_schema(&display)?;
        release(&display)?
    };
    let dev = action == "dev"
        || (action == "base"
            && previous != "base"
            && checked(format!("if {}; then echo RAM; fi", ram_mount()))? == "RAM");
    let boot = if dev
        && checked(format!(
            "if cmp -s {ROOT}/launcher {START}; then echo installed; fi"
        ))? != "installed"
    {
        if checked(format!(
            "if test {START} -ef {BASE}/ota/dispatcher; then echo ota; fi"
        ))? == "ota"
        {
            ota_guard()
        } else {
            promote::pending_guard(&work)?
        }
    } else {
        format!("cmp -s launcher {START}")
    };
    let prefix = guard(&work, &previous, &boot);
    if dev {
        live_sample(&work)?;
        if previous == "base"
            && checked(format!("{prefix}sha256sum air-display"))?
                .split_whitespace()
                .next()
                == Some(&target)
        {
            target = "base".into();
        }
    }
    if previous == target {
        println!("already selected {target}");
        return Ok(());
    }
    if !dev {
        ensure!(verify()? == work, "session changed");
    }
    checked(format!("{prefix}mkdir {work}/panel.lock"))?;
    let result = (|| -> Result<()> {
        if target != "base" {
            if dev {
                prepare_ram(
                    &prefix,
                    &previous,
                    fs::metadata(&display)?.len().div_ceil(1024),
                )?;
            }
            upload(&prefix, &target, &display, dev)?;
        }
        switch(&prefix, &work, &previous, &target, dev)?;
        if dev && previous != "base" {
            let old = panel_path(&previous)?;
            checked(
                guard(&work, &target, &boot)
                    + &ram_mount()
                    + &format!(
                        r###"
test "$(sha256sum {old} | awk '{{print $1}}')" = {previous}
rm {old}
rmdir panels/{previous}
"###
                    ),
            )?;
        }
        Ok(())
    })();
    let cleanup = checked(format!("rmdir {work}/panel.lock"));
    let leftover = format!("remove {work}/panel.lock over USB before the next panel command");
    settle(result, cleanup, &leftover)
}
