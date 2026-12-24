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
{CO2_CHECK}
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
    // start.sh, a retry copies the same files again and finishes here.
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
/// The launcher starts the CGS1 here, so no update manager is in use: whatever
/// a rollback or a replaced installation left in `ota` is stale and goes. Only
/// the key is replaced and `result` stays, so older releases remain refused.
fn bootstrap(tmp: &str, current: &str) -> String {
    upgrade::stage_lock()
        + &format!(
            r###"
test ! -L {BASE}
test ! -L {BASE}/ota
test {ROOT}/launcher -ef {START}
d={BASE}/ota
if test ! -e "$d"; then
    d={BASE}/.ota-bootstrap
    test ! -L "$d"
    test -d "$d" || mkdir -m 700 "$d"
fi
test -d "$d"
cd "$d"
rm -rf disabled starting install trial candidate previous ready signed incoming rejected trash .journal
rm -f dispatcher watch pending active public.key original
cp {tmp}/dispatcher {tmp}/watch {tmp}/public.key {ROOT}/original ./
echo {current} >active
chmod 700 dispatcher watch original
chmod 600 public.key active
sync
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

/// Dispatcher and supervisor shipped with the project key up to 0.2.13.
pub(super) fn released(original: &str) -> Result<[&'static str; 2]> {
    match original {
        ORIGINAL => Ok([
            "7a6727db9cb5b8d1be545ba34d73b0e3f2a92669decab6cd9f20c08c69059e6e",
            "31d7f682e5d1524b17711db81875e2636aa7f79bf6f35f894d88ae25c08581f4",
        ]),
        usb::STOCK => Ok([
            "fe8eecd518a59560e7e3449e414d65fa60bbc9407fee6d0218c7f9deee649ac2",
            "c58eac0552412d47cc84c65fca166cb85cb7fa33487431047a45087f6c6d4829",
        ]),
        _ => bail!("unsupported startup"),
    }
}

/// Scripts to install, and the only other pair that may be in their place.
pub(super) struct Exchange {
    pub files: [PathBuf; 2],
    pub old: [String; 2],
    pub key: String,
    pub original: String,
}

fn exchange_check(work: &str, x: &Exchange, new: &[String; 2], pins: &[String; 2]) -> String {
    let [manifest, launcher] = pins;
    promote::active_pins(work, &x.original, manifest, launcher)
        + &format!(
            r#"
test "$(cat {work}/panel.version)" = base
test "$(cat {BASE}/ota/active)" = {manifest}
grep -Eq '^(Charging|Full)$' /sys/class/power_supply/battery/status
test "$(cat /sys/class/power_supply/battery/capacity)" -ge 50
cd {BASE}/ota
test ! -L {BASE}/ota
for f in install trial previous disabled starting; do test ! -e $f; test ! -L $f; done
{key}
cmp -s original {ROOT}/original
test {ROOT}/launcher -ef {START} || test dispatcher -ef {START}
one() {{ test -f $1; test ! -L $1; h=$(sha256sum $1 | awk '{{print $1}}'); test $h = $2 || test $h = $3; }}
one dispatcher {od} {nd}
one watch {ow} {nw}
"#,
            key = pin("public.key", &x.key),
            od = x.old[0],
            nd = new[0],
            ow = x.old[1],
            nw = new[1],
        )
}

/// The dispatcher pins the supervisor, so the two cannot change separately.
/// Boot through the launcher of the confirmed pair while they differ. A power
/// loss there starts the same programs without OTA, and a retry completes it.
pub(super) fn exchange(work: &str, x: &Exchange) -> Result<()> {
    let new = [sha(&x.files[0])?, sha(&x.files[1])?];
    for file in &x.files {
        syntax(file)?;
    }
    // Only the launcher rewritten for this manifest can start the pair.
    let found = checked(format!(
        r#"cd {ROOT}
m=$(sha256sum manifest | awk '{{print $1}}')
test "$(grep -c "root/manifest\")\" = $m &&" launcher)" = 1
sh -n launcher
test -x launcher
echo "$m $(sha256sum launcher | awk '{{print $1}}')""#
    ))?;
    let (manifest, launcher) = found.split_once(' ').context("invalid launcher")?;
    ensure!(
        valid_digest(manifest) && valid_digest(launcher),
        "invalid launcher"
    );
    let check = exchange_check(work, x, &new, &[manifest.into(), launcher.into()]);
    if checked(format!(
        "{check}if test dispatcher -ef {START} && test $(sha256sum dispatcher | awk '{{print $1}}') = {} && test $h = {}; then echo done; fi",
        new[0], new[1]
    ))? == "done"
    {
        println!("These startup scripts are already installed.");
        return Ok(());
    }
    usb::receive(&x.files, |tmp| {
        checked(
            upgrade::stage_lock()
                + &format!(
                    r#"cd {BASE}/ota
rm -f dispatcher.next watch.next start.next
cp {tmp}/dispatcher dispatcher.next
cp {tmp}/watch watch.next
chmod 700 dispatcher.next watch.next
sync
{}{}"#,
                    pin("dispatcher.next", &new[0]),
                    pin("watch.next", &new[1])
                ),
        )?;
        checked(
            upgrade::stage_lock()
                + &check
                + &format!(
                    r#"
trap '' 1 2 13 15
if test ! {ROOT}/launcher -ef {START}; then
ln -f {ROOT}/launcher start.next
sync
mv -f start.next {START}
sync
fi
test {ROOT}/launcher -ef {START}
mv -f watch.next watch
mv -f dispatcher.next dispatcher
sync
test "$(sha256sum dispatcher | awk '{{print $1}}')" = {}
test "$(sha256sum watch | awk '{{print $1}}')" = {}
ln -f dispatcher start.next
sync
mv -f start.next {START}
sync
test dispatcher -ef {START}
"#,
                    new[0], new[1]
                ),
        )?;
        Ok(())
    })
}

/// Replace the startup scripts of an installation with OTA, or put back the
/// ones saved on this computer by the replacement.
pub(super) fn replace(dir: &Path, key: Option<&Path>, original: &str) -> Result<()> {
    ensure!(
        installed_programs()? == device_paths::Programs::CURRENT,
        "update the programs first"
    );
    let old = released(original)?.map(str::to_owned);
    let work = verify_for(original)?;
    let device_key = checked(format!("sha256sum {BASE}/ota/public.key"))?
        .split_whitespace()
        .next()
        .context("missing public key")?
        .to_owned();
    let saved = dir.join("startup-scripts");
    let out = tempfile::tempdir()?;
    let files = ["dispatcher", "watch"].map(|name| out.path().join(name));
    let Some(key) = key else {
        // Undo: the saved pair replaces the current one.
        for (i, name) in ["dispatcher", "watch"].iter().enumerate() {
            fs::write(&files[i], usb::startup(&saved.join(name))?)?;
            ensure!(sha(&files[i])? == old[i], "invalid saved startup scripts");
        }
        let current = ["dispatcher", "watch"].map(|n| checked(format!("sha256sum {BASE}/ota/{n}")));
        let [a, b] = current;
        let current = [a?, b?].map(|s| s.split_whitespace().next().unwrap_or("").to_owned());
        ensure!(current.iter().all(|h| valid_digest(h)), "invalid checksum");
        exchange(
            &work,
            &Exchange {
                files,
                old: current,
                key: device_key,
                original: original.into(),
            },
        )?;
        println!("Previous startup scripts restored. No reboot requested.");
        return Ok(());
    };
    let key = usb::startup(key)?;
    ensure!(
        digest(&key) == device_key,
        "the monitor trusts another public key"
    );
    let (dispatcher, watch) = scripts(&key, original)?;
    fs::write(&files[0], dispatcher)?;
    fs::write(&files[1], watch)?;
    // Keep the working pair on this computer before touching the monitor.
    for (name, hash) in ["dispatcher", "watch"].iter().zip(&old) {
        let to = saved.join(name);
        if to.try_exists()? {
            ensure!(sha(&to)? == *hash, "invalid saved startup scripts");
            continue;
        }
        let pulled = out.path().join(format!("{name}.old"));
        adb(&["pull", &format!("{BASE}/ota/{name}"), super::path(&pulled)?])?;
        ensure!(
            sha(&pulled)? == *hash,
            "unknown startup scripts. Nothing was changed"
        );
        usb::save(&saved, name, &fs::read(&pulled)?)?;
    }
    exchange(
        &work,
        &Exchange {
            files,
            old,
            key: device_key,
            original: original.into(),
        },
    )?;
    println!("Startup scripts replaced. They take over after a restart. No reboot requested.");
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
    let prepare = bootstrap("/tmp/air-station.123456", &hash);
    assert!(prepare.len() + 80 < 4096, "{}", prepare.len());
    Ok(())
}

#[test]
fn enabling_again_after_a_rollback_drops_the_stale_state() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let base = tmp.path().canonicalize()?;
    let [root, ota, staged] = ["appliance", "ota", "staged"].map(|d| base.join(d));
    for dir in [&root, &ota, &staged] {
        fs::create_dir(dir)?;
    }
    fs::write(root.join("launcher"), "launcher")?;
    fs::write(root.join("original"), "OEM")?;
    fs::hard_link(root.join("launcher"), base.join("start"))?;
    for name in ["dispatcher", "watch", "public.key"] {
        fs::write(staged.join(name), format!("new {name}"))?;
        fs::write(ota.join(name), "old")?;
    }
    for name in ["disabled", "install", "trial", "active"] {
        fs::write(ota.join(name), "stale")?;
    }
    for dir in ["ready", "previous", "incoming"] {
        fs::create_dir(ota.join(dir))?;
        fs::write(ota.join(dir).join("manifest"), "stale")?;
    }
    fs::write(ota.join("result"), "rolled_back 7\n")?;
    let script = bootstrap(path(&staged)?, "current")
        .strip_prefix(&upgrade::stage_lock())
        .context("lock")?
        .replace(START, path(&base.join("start"))?)
        .replace(ROOT, path(&root)?)
        .replace(BASE, path(&base)?);
    let run = || -> Result<bool> {
        Ok(std::process::Command::new("sh")
            .args(["-ec", &script])
            .status()?
            .success())
    };
    assert!(run()?);
    for name in [
        "disabled", "install", "trial", "ready", "previous", "incoming",
    ] {
        assert!(!ota.join(name).exists(), "{name}");
    }
    assert_eq!(fs::read_to_string(ota.join("active"))?, "current\n");
    assert_eq!(fs::read_to_string(ota.join("watch"))?, "new watch");
    assert_eq!(fs::read_to_string(ota.join("result"))?, "rolled_back 7\n");
    // While the update manager starts the CGS1, its state is left alone.
    fs::remove_file(base.join("start"))?;
    fs::hard_link(ota.join("dispatcher"), base.join("start"))?;
    fs::write(ota.join("install"), "8\n")?;
    assert!(!run()?);
    assert!(ota.join("install").exists());
    Ok(())
}
