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
    provision(path, ORIGINAL, current.manifest, |_| {
        Ok(vec![current.launcher.to_owned()])
    })
}

/// `launchers` gets the public key and returns the launchers that this pair
/// can have been installed with.
pub(super) fn provision(
    path: &Path,
    original: &str,
    current: &str,
    launchers: impl FnOnce(&[u8]) -> Result<Vec<String>>,
) -> Result<()> {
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
    let installed = checked(format!("sha256sum {ROOT}/launcher"))?;
    let launcher = launchers(&public_key)?
        .into_iter()
        .find(|hash| installed.split_whitespace().next() == Some(hash.as_str()))
        .context("Local Air was installed by another version of the installer")?;
    let check = preflight(&work, original, current, &launcher);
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

/// Checksums of a dispatcher and the supervisor it pins.
type Pair = [String; 2];

/// Every dispatcher and supervisor shipped with the project key, oldest first.
/// The browser installer reads the same file.
pub(super) fn released(original: &str) -> Result<Vec<Pair>> {
    let list: serde_json::Value = serde_json::from_str(include_str!(
        "../../../station/scripts/appliance/released.json"
    ))?;
    let pairs = list["startup"]
        .get(original)
        .context("unsupported startup")?;
    Ok(serde_json::from_value(pairs.clone())?)
}

/// The released pair a replacement starts from. An interrupted one leaves the
/// new supervisor beside the previous dispatcher.
fn previous(released: Vec<Pair>, installed: &Pair, new: &Pair) -> Result<Pair> {
    if installed == new {
        return Ok(new.clone());
    }
    released
        .into_iter()
        .find(|old| old[0] == installed[0] && (old[1] == installed[1] || new[1] == installed[1]))
        .context("unknown startup scripts. Nothing was changed")
}

/// Keep the working pair on this computer before touching the monitor. Each
/// pair has a folder, so a later replacement leaves the earlier one alone.
fn keep_startup(dir: &Path, old: &Pair, pull: impl Fn(&str) -> Result<Vec<u8>>) -> Result<()> {
    let to = dir.join(format!("{SAVED}-{}", &old[0][..8]));
    for (name, hash) in ["dispatcher", "watch"].iter().zip(old) {
        let file = to.join(name);
        if file.try_exists()? {
            ensure!(sha(&file)? == *hash, "invalid saved startup scripts");
            continue;
        }
        let bytes = pull(name)?;
        ensure!(
            digest(&bytes) == *hash,
            "unknown startup scripts. Nothing was changed"
        );
        usb::save(&to, name, &bytes)?;
    }
    Ok(())
}
const SAVED: &str = "startup-scripts";

/// The newest saved pair older than the installed one. Installers up to 0.2.16
/// saved a single pair without its checksum in the name.
fn saved_startup(dir: &Path, released: &[Pair], installed: &Pair) -> Result<[Vec<u8>; 2]> {
    let end = match released.iter().position(|pair| pair[0] == installed[0]) {
        Some(n) if released[n] == *installed => n,
        // Interrupted, so the pair of this dispatcher is not complete.
        Some(n) => n + 1,
        None => released.len(),
    };
    for pair in released[..end].iter().rev() {
        for name in [format!("{SAVED}-{}", &pair[0][..8]), SAVED.to_owned()] {
            let from = dir.join(name);
            if !from.join("dispatcher").try_exists()? || !from.join("watch").try_exists()? {
                continue;
            }
            let files = [
                usb::startup(&from.join("dispatcher"))?,
                usb::startup(&from.join("watch"))?,
            ];
            if files.iter().map(|f| digest(f)).eq(pair.iter().cloned()) {
                return Ok(files);
            }
        }
    }
    bail!("no saved startup scripts on this computer")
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
    let released = released(original)?;
    let work = verify_for(original)?;
    let on_device = |name: &str| -> Result<String> {
        let sum = checked(format!("sha256sum {BASE}/ota/{name}"))?;
        let hash = sum.split_whitespace().next().unwrap_or("");
        ensure!(valid_digest(hash), "invalid checksum");
        Ok(hash.to_owned())
    };
    let device_key = on_device("public.key")?;
    let installed = [on_device("dispatcher")?, on_device("watch")?];
    let out = tempfile::tempdir()?;
    let files = ["dispatcher", "watch"].map(|name| out.path().join(name));
    let Some(key) = key else {
        // Undo: the saved pair replaces the current one.
        let saved = saved_startup(dir, &released, &installed)?;
        for (file, bytes) in files.iter().zip(saved) {
            fs::write(file, bytes)?;
        }
        exchange(
            &work,
            &Exchange {
                files,
                old: installed,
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
    let new = [digest(dispatcher.as_bytes()), digest(watch.as_bytes())];
    fs::write(&files[0], dispatcher)?;
    fs::write(&files[1], watch)?;
    let old = previous(released, &installed, &new)?;
    if old != new {
        keep_startup(dir, &old, |name| {
            let pulled = out.path().join(format!("{name}.old"));
            adb(&["pull", &format!("{BASE}/ota/{name}"), super::path(&pulled)?])?;
            Ok(fs::read(&pulled)?)
        })?;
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
fn startup_scripts_and_guard_are_listed_for_later_updates() -> Result<()> {
    // The public half of the release key, as in site/.vitepress/theme/usb-pin.ts.
    let key: [u8; 32] = std::array::from_fn(|i| {
        let hex = "2e6d4973f48dfdd1314fe470a10c6c56d5929d1dde2d261c14c6ac5d29b86b44";
        u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap()
    });
    let hint = "add it to released.json, in place of the last entry if no release has that one";
    for original in [ORIGINAL, usb::STOCK] {
        let (dispatcher, watch) = scripts(&key, original)?;
        let pair = [digest(dispatcher.as_bytes()), digest(watch.as_bytes())];
        assert_eq!(released(original)?.last(), Some(&pair), "{hint}");
    }
    let list: serde_json::Value = serde_json::from_str(include_str!(
        "../../../station/scripts/appliance/released.json"
    ))?;
    let guard = digest(template("appliance-guard.sh")?.as_bytes());
    let last = list["guards"].as_array().and_then(|g| g.last());
    assert_eq!(last, Some(&guard.into()), "{hint}");
    assert!(released("unknown").is_err());
    Ok(())
}

#[test]
fn every_released_pair_can_be_replaced_and_put_back() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    // As created by select() for a connected monitor.
    let folder = |name: &str| -> Result<PathBuf> {
        let dir = tmp.path().join(name);
        std::os::unix::fs::DirBuilderExt::mode(&mut fs::DirBuilder::new(), 0o700).create(&dir)?;
        Ok(dir)
    };
    let dir = folder("device")?;
    let text = |name: &str, n: usize| format!("#!/bin/sh\n# {name} {n}\n").into_bytes();
    let pairs: Vec<Pair> = (0..3)
        .map(|n| ["dispatcher", "watch"].map(|name| digest(&text(name, n))))
        .collect();
    let new = &pairs[2];
    assert!(saved_startup(&dir, &pairs, new).is_err());
    for n in 0..2 {
        assert_eq!(previous(pairs.clone(), &pairs[n], new)?, pairs[n]);
        // Interrupted between the two renames, after the pair was saved.
        let mixed = [pairs[n][0].clone(), new[1].clone()];
        assert_eq!(previous(pairs.clone(), &mixed, new)?, pairs[n]);
        assert!(keep_startup(&dir, &pairs[n], |name| Ok(text(name, 2))).is_err());
        keep_startup(&dir, &pairs[n], |name| Ok(text(name, n)))?;
        keep_startup(&dir, &pairs[n], |_| bail!("already saved"))?;
        assert_eq!(
            saved_startup(&dir, &pairs, new)?,
            ["dispatcher", "watch"].map(|name| text(name, n))
        );
    }
    assert_eq!(&previous(pairs.clone(), new, new)?, new);
    // Two undos in a row go back one release each.
    assert_eq!(
        saved_startup(&dir, &pairs, &pairs[1])?[0],
        text("dispatcher", 0)
    );
    assert!(saved_startup(&dir, &pairs, &pairs[0]).is_err());
    for unknown in [
        [digest(b"other"), pairs[0][1].clone()],
        [pairs[0][0].clone(), pairs[1][1].clone()],
        [new[0].clone(), pairs[0][1].clone()],
    ] {
        assert!(previous(pairs.clone(), &unknown, new).is_err());
    }
    // Either half of an interrupted replacement can still be undone.
    let mixed = [pairs[0][0].clone(), new[1].clone()];
    assert_eq!(
        saved_startup(&dir, &pairs, &mixed)?[0],
        text("dispatcher", 0)
    );
    // The folder of an earlier installer.
    let old = folder("old")?;
    for name in ["dispatcher", "watch"] {
        usb::save(&old.join(SAVED), name, &text(name, 0))?;
    }
    assert_eq!(saved_startup(&old, &pairs, new)?[1], text("watch", 0));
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
