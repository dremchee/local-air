//! Opt in on an already running, USB-pinned base. Never reboot here.
use super::*;

pub(super) fn scripts(public_key: &[u8], original: &str) -> Result<(String, String)> {
    ensure!(
        public_key.len() == 32 && public_key.iter().any(|b| *b != 0),
        "expected a raw 32-byte Ed25519 public key"
    );
    let common = template("appliance-ota-common.sh")?
        .replace("@ORIGINAL@", original)
        .replace("@KEY@", &digest(public_key));
    let watch = template("appliance-ota-watch.sh.in")?
        .replace("@COMMON@", &common)
        .replace("@GUARD@", &template("appliance-guard.sh")?);
    let dispatcher = template("appliance-ota.sh.in")?
        .replace("@COMMON@", &common)
        .replace("@WIFI@", &template("appliance-wifi.sh")?)
        .replace("@ORIGINAL@", original)
        .replace("@WATCH@", &digest(watch.as_bytes()));
    Ok((dispatcher, watch))
}

pub(super) fn preflight(work: &str, original: &str, manifest: &str, launcher: &str) -> String {
    promote::active_pins(work, original, manifest, launcher)
        + &format!(
            r#"
test launcher -ef {START}
test "$(cat {work}/panel.version)" = base
test -x /usr/bin/flock
test ! -e {BOOT}
test -f {HISTORY}
grep -qx co2_type=2 /data/etc/setting.ini
grep -q '^/dev/rknand_data /data ext4 rw,' /proc/mounts
grep -Eq '^(Charging|Full)$' /sys/class/power_supply/battery/status
test "$(cat /sys/class/power_supply/battery/capacity)" -ge 50
df -k /data | awk 'NR==2 {{ok=($4>12544)}} END{{exit !ok}}'
ls -ldn {BASE} | awk '$1=="drwx------" && $3==0 {{ok=1}} END{{exit !ok}}'
"#
        )
}

fn activate(
    work: &str,
    current: &str,
    preflight: &str,
    dispatcher: &str,
    watch: &str,
    key: &str,
) -> String {
    // If USB died after publishing the private directory but before linking
    // start.sh, a retry may only finish the exact same bootstrap.
    upgrade::stage_lock()
        + preflight
        + &format!(
            r###"
test ! -L {BASE}/ota
d={BASE}/ota
if test ! -e "$d"; then d={BASE}/.ota-bootstrap; fi
test -d "$d"
test ! -L "$d"
ls -ldn "$d" | awk '$1=="drwx------" && $3==0 {{ok=1}} END{{exit !ok}}'
cd "$d"
for f in dispatcher watch public.key original active; do test -f "$f"; test ! -L "$f"; done
test "$(cat active)" = {current}
test "$(sha256sum dispatcher | awk '{{print $1}}')" = {dispatcher}
test "$(sha256sum watch | awk '{{print $1}}')" = {watch}
test "$(sha256sum public.key | awk '{{print $1}}')" = {key}
cmp -s original {ROOT}/original
sh -n dispatcher
sh -n watch
for f in install trial previous disabled starting ready; do test ! -e "$f"; test ! -L "$f"; done
if test "$d" != {BASE}/ota; then mv "$d" {BASE}/ota; fi
ln -f dispatcher pending
sync
test {ROOT}/launcher -ef {START}
test ! -e {work}/return.request
mv -f pending {START}
sync
test dispatcher -ef {START}
"###
        )
}

pub fn enable(path: &Path) -> Result<()> {
    checked(upgrade::preflight(&session()?, 12544))?;
    let current = releases::CURRENT;
    provision(path, ORIGINAL, current.manifest, current.launcher)
}

pub(super) fn provision(path: &Path, original: &str, current: &str, launcher: &str) -> Result<()> {
    ensure!(
        path.symlink_metadata()?.is_file() && path.metadata()?.len() == 32,
        "expected a regular 32-byte public key file"
    );
    let public_key = fs::read(path)?;
    ensure!(
        installed_programs()? == device_paths::Programs::CURRENT,
        "use the matching USB installer to provision an earlier installation"
    );
    let (dispatcher, watch) = scripts(&public_key, original)?;
    let out = tempfile::tempdir()?;
    let files = ["dispatcher", "watch", "public.key"].map(|name| out.path().join(name));
    fs::write(&files[0], &dispatcher)?;
    fs::write(&files[1], &watch)?;
    fs::write(&files[2], &public_key)?;
    syntax(&files[0])?;
    syntax(&files[1])?;
    let work = session()?;
    let check = preflight(&work, original, current, launcher);
    checked(&check)?;
    ensure!(verify_for(original)? == work, "appliance session changed");
    send(&files, &work, current, &check)
}

/// Copy the three files from a USB staging directory into a private bootstrap.
fn bootstrap(tmp: &str, current: &str) -> String {
    upgrade::stage_lock()
        + &format!(
            r###"
test ! -L {BASE}
test ! -L {BASE}/ota
test {ROOT}/launcher -ef {START}
if test ! -e {BASE}/ota; then
    d={BASE}/.ota-bootstrap
    test ! -L "$d"
    if test -d "$d"; then
        rm -f "$d/dispatcher" "$d/watch" "$d/active" "$d/public.key" "$d/original"
        rmdir "$d"
    fi
    mkdir -m 700 "$d"
    cp {tmp}/dispatcher {tmp}/watch {tmp}/public.key {ROOT}/original "$d/"
    echo {current} >"$d/active"
    chmod 700 "$d/dispatcher" "$d/watch" "$d/original"
    chmod 600 "$d/public.key" "$d/active"
    sync
fi
"###
        )
}

/// The same opt-in for the browser installer: dispatcher, watch, public key,
/// then the bootstrap and commit scripts with @WORK@, @LAUNCHER@ and @TMP@.
pub(crate) fn browser(public_key: &[u8], original: &str, current: &str) -> Result<[String; 4]> {
    let (dispatcher, watch) = scripts(public_key, original)?;
    let check = preflight("@WORK@", original, current, "@LAUNCHER@");
    let commit = activate(
        "@WORK@",
        current,
        &check,
        &digest(dispatcher.as_bytes()),
        &digest(watch.as_bytes()),
        &digest(public_key),
    );
    Ok([dispatcher, watch, bootstrap("@TMP@", current), commit])
}

pub(super) fn send(files: &[PathBuf; 3], work: &str, current: &str, check: &str) -> Result<()> {
    let commit = activate(
        work,
        current,
        check,
        &sha(&files[0])?,
        &sha(&files[1])?,
        &sha(&files[2])?,
    );
    usb::receive(files, |tmp| {
        checked(bootstrap(tmp, current))?;
        checked(commit)?;
        Ok(())
    })?;
    println!("OTA dispatcher enabled for the next boot. No reboot requested.");
    Ok(())
}

#[test]
fn provision_is_bounded_and_syntax_checked() -> Result<()> {
    assert!(scripts(&[0; 32], ORIGINAL).is_err());
    assert!(scripts(&[5; 64], ORIGINAL).is_err());
    let (dispatcher, watch) = scripts(&[1; 32], ORIGINAL)?;
    let dir = tempfile::tempdir()?;
    for script in [dispatcher, watch] {
        let p = dir.path().join("start");
        fs::write(&p, script)?;
        syntax(&p)?;
    }
    let hash = "a".repeat(64);
    let work = "/tmp/air-station.123456";
    let commit = activate(
        work,
        &hash,
        &preflight(work, &hash, &hash, &hash),
        &hash,
        &hash,
        &hash,
    );
    assert!(commit.len() + 80 < 4096, "{}", commit.len());
    Ok(())
}
