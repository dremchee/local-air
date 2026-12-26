//! Rebuild only the confirmed OTA programs. The active digest stays on the
//! monitor. A saved copy can neither select a version nor change startup.
use super::*;

const PROGRAMS: [&str; 3] = ["air-service", "air-display", "appliance-guard.sh"];

struct Confirmed {
    active: String,
    original: String,
    check: String,
}

fn confirmed() -> Result<Confirmed> {
    let layout = format!(
        r#"
d={BASE}/ota
c={CONTROL}
file() {{ test -f "$1" && test ! -L "$1" || exit 1; }}
absent() {{ test ! -e "$1" && test ! -L "$1"; }}
hash() {{ sha256sum "$1" | awk '{{print $1}}'; }}
for dir in {BASE} {ROOT} "$d" "$c"; do
    test ! -L "$dir"
    ls -ldn "$dir" | awk '$1=="drwx------" && $3==0 {{ok=1}} END{{exit !ok}}'
done
file /data/etc/adb_flag
file /data/etc/arm_passed.txt
awk -v base={BASE} '
    $1=="/dev/rknand_data" && $2=="/data" && $3=="ext4" && $4~/^rw,/ {{ok=1}}
    index($2,base)==1 {{busy=1}}
    END {{exit !(ok && !busy)}}' /proc/mounts
cd "$d"
for f in active dispatcher watch original public.key {START}; do file "$f"; done
test dispatcher -ef {START}
test "$(wc -c <active)" -eq 65
for f in trial install previous starting; do absent "$f" || exit 1; done
"#
    );
    let report = checked(format!(
        "{layout}cat active\nhash dispatcher\nhash watch\nhash original"
    ))?;
    let fields = report.lines().collect::<Vec<_>>();
    let [active, dispatcher, watch, original] = fields.as_slice() else {
        bail!("invalid OTA state");
    };
    ensure!(fields.iter().all(|s| valid_digest(s)), "invalid OTA digest");
    let pair = [dispatcher.to_string(), watch.to_string()];
    let expected = [STOCK, ORIGINAL]
        .into_iter()
        .find(|o| ota::released(o).is_ok_and(|pairs| pairs.contains(&pair)))
        .context("unknown OTA startup scripts")?;
    let check = layout
        + &format!(
            r#"
test "$(cat active)" = {active}
test "$(hash dispatcher)" = {dispatcher}
test "$(hash watch)" = {watch}
test "$(hash original)" = {expected}
test "$(wc -c <public.key)" -eq 32
key=$(hash public.key)
test "${{#key}}" = 64
grep -Fq "$key" watch
cd {ROOT}
file original
cmp -s original "$d/original"
file launcher
test -x launcher
file keep
"#
        );
    Ok(Confirmed {
        active: active.to_string(),
        original: original.to_string(),
        check,
    })
}

fn manifest(copy: &Path, state: &Confirmed, stage: Option<&Path>) -> Result<String> {
    let folder = fs::File::from(open(copy, read_flags() | OFlags::DIRECTORY, Mode::empty())?);
    check_directory(&folder.metadata()?, copy)?;
    let mut text = format!("{}  original\n", state.original);
    for name in PROGRAMS {
        let file = fs::File::from(openat(&folder, name, read_flags(), Mode::empty())?);
        let meta = file.metadata()?;
        ensure!(
            meta.is_file()
                && meta.nlink() == 1
                && meta.mode() & 0o077 == 0
                && meta.uid() == rustix::process::geteuid().as_raw(),
            "unsafe recovery file {name}"
        );
        let mut bytes = Vec::new();
        file.take(16 * 1024 * 1024 + 1).read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= 16 * 1024 * 1024, "oversize recovery file");
        text.push_str(&format!("{}  {name}\n", digest(&bytes)));
        if let Some(dir) = stage {
            fs::write(dir.join(name), bytes)?;
        }
    }
    ensure!(
        digest(text.as_bytes()) == state.active,
        "copy does not match the confirmed OTA release"
    );
    Ok(text)
}

fn snapshot(copy: &Path, state: &Confirmed) -> Result<()> {
    let check = format!(
        r#"{}
file "$c/ready"
file "$c/ota"
for f in "$c/returned" "$c/recovery" "$c/result" "$d/disabled"; do absent "$f" || exit 1; done
for f in air-service air-display appliance-guard.sh manifest; do file "$f"; done
test "$(hash manifest)" = {}
test -x air-service
test -x air-display
"#,
        state.check, state.active
    );
    checked(&check).context("expected a healthy confirmed OTA session")?;
    if !copy.try_exists()? {
        let parent = copy.parent().context("missing recovery directory")?;
        let tmp = tempfile::tempdir_in(parent)?;
        fs::set_permissions(tmp.path(), fs::Permissions::from_mode(0o700))?;
        for name in PROGRAMS {
            let dest = tmp.path().join(name);
            adb(&["pull", &format!("{ROOT}/{name}"), path(&dest)?])?;
            ensure!(dest.symlink_metadata()?.is_file(), "invalid USB copy");
            fs::set_permissions(&dest, fs::Permissions::from_mode(0o600))?;
            fs::File::open(dest)?.sync_all()?;
        }
        manifest(tmp.path(), state, None)?;
        checked(&check)?;
        fs::File::open(tmp.path())?.sync_all()?;
        fs::rename(tmp.path(), copy)?;
        fs::File::open(parent)?.sync_all()?;
    }
    manifest(copy, state, None)?;
    println!("Verified recovery copy {}", copy.display());
    Ok(())
}

fn repair(copy: &Path, state: &Confirmed) -> Result<()> {
    let temp = tempfile::tempdir()?;
    fs::set_permissions(temp.path(), fs::Permissions::from_mode(0o700))?;
    let text = manifest(copy, state, Some(temp.path()))
        .context("need a verified recovery-save copy of this exact release")?;
    let mut files = PROGRAMS.map(|name| temp.path().join(name)).to_vec();
    let list = temp.path().join("manifest");
    fs::write(&list, text)?;
    files.push(list);
    let check = state.check.clone()
        + &upgrade::stage_lock()
        + &format!(
            r#"
if absent "$c/recovery"; then file "$c/returned"; else file "$c/recovery"; fi
command -v pidof >/dev/null
if pidof air-service >/dev/null || pidof air-display >/dev/null; then exit 1; fi
grep -Eq '^(Charging|Full)$' /sys/class/power_supply/battery/status
test "$(cat /sys/class/power_supply/battery/capacity)" -ge 50
for f in air-service air-display appliance-guard.sh manifest .repair "$d/disabled"; do
    absent "$f" || file "$f"
done
{}"#,
            space(RESERVE + size(&files)?.div_ceil(1024))
        );
    checked(&check)
        .context("repair requires a failed OTA boot, external power and at least 50% charge")?;
    receive(&files, |tmp| {
        checked_timeout(
            format!(
                r#"{check}
checksums() {{
    (cd {ROOT} && sha256sum original)
    sha256sum air-service air-display appliance-guard.sh
}}
verify() (
    cd "$1" || exit 1
    for f in manifest air-service air-display appliance-guard.sh; do file "$f"; done
    test "$(hash manifest)" = {active} || exit 1
    test "$(checksums | sha256sum | awk '{{print $1}}')" = {active}
)
verify {tmp}
# Keep boot disabled across an interrupted replacement. Each rename
# publishes a complete file and only the confirmed bytes can be installed.
if absent "$d/disabled"; then touch "$d/disabled"; fi
sync
for f in air-service air-display appliance-guard.sh manifest; do
    case "$f" in air-*) mode=700;; *) mode=600;; esac
    if test -f "$f" && cmp -s "$f" "{tmp}/$f"; then
        if test "$mode" = 600 || test -x "$f"; then continue; fi
    fi
    rm -f .repair
    cp "{tmp}/$f" .repair
    chmod "$mode" .repair
    cmp -s .repair "{tmp}/$f"
    mv -f .repair "$f"
done
test -x air-service
test -x air-display
sync
verify .
test "$(cat "$d/active")" = {active}
rm "$d/disabled"
sync
"#,
                active = state.active
            ),
            90,
        )?;
        Ok(())
    })?;
    println!("Confirmed programs restored. Restart normally, then check local-air status.");
    Ok(())
}

pub(crate) fn run(dir: &Path, restore: bool) -> Result<()> {
    let state = confirmed().context("expected an intact OTA dispatcher and no pending update")?;
    let parent = dir.parent().context("missing backup root")?;
    let copy = dir.join(format!("recovery-{}", state.active));
    if restore {
        for path in [parent, dir] {
            check_directory(&path.symlink_metadata()?, path)?;
        }
        repair(&copy, &state)
    } else {
        private_dir(parent)?;
        private_dir(dir)?;
        snapshot(&copy, &state)
    }
}
