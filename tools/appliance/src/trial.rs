//! Keep an installed development pair or return to the OEM boot.
use super::*;
use releases::CURRENT;

pub(super) fn keep_progress(work: &str) -> String {
    format!(
        r###"
read_pair() {{
    test -f {work}/pair.health && test ! -L {work}/pair.health || return 1
    awk -F '[= ]' '
        /^cycle=[1-9][0-9]* displayed=[1-9][0-9]*$/ {{worker=$2; panel=$4}}
        END {{
            if (NR == 1 && panel > 0 && worker >= panel && worker-panel <= 6)
                print worker, panel
        }}' {work}/pair.health
}}
set -- $(read_pair)
test "$#" = 2
first=$1
shown=$2
sleep 8
set -- $(read_pair)
test "$#" = 2
test "$1" -gt "$first"
test "$2" -gt "$shown"
test "$2" -ge 20
test ! -e {work}/panel.stop
test ! -e {work}/station.stop
test ! -e {work}/return.request
test ! -e {work}/shutdown.request
test -f {work}/shutdown.token
"###
    )
}
pub(super) fn keep() -> Result<()> {
    let work = verify()?;
    // A pinned base is already on the device: promote its own launcher, so
    // whatever sits in the local ARM target directory does not matter.
    let installed = checked(format!(
        "cd {ROOT}\nsha256sum manifest launcher | awk '{{print $1}}'"
    ))?;
    let pinned = is_current(&installed);
    let staged = checked(format!("cd {ROOT}\nmktemp ./promotion.XXXXXX"))?;
    let staged = staged.strip_prefix("./").unwrap_or(&staged).to_owned();
    check_tmp(&staged, "promotion.")?;
    let promoted = if pinned {
        println!("Installed base matches CURRENT in pins.txt, keeping its launcher.");
        checked(format!("cd {ROOT}\ncat launcher >{staged}"))
            .and_then(|_| promote(&work, &staged, CURRENT.manifest, CURRENT.launcher))
    } else {
        local_launcher(&work, &staged)
    };
    // After a successful promotion the file has been renamed to launcher.
    let cleanup = checked(format!(
        "cd {ROOT}\nif test -f {staged} && test ! -L {staged}; then rm -f {staged}; fi"
    ));
    settle(
        promoted,
        cleanup,
        &format!("Remove {ROOT}/{staged} on the CGS1 by hand."),
    )
}
/// The `sha256sum manifest launcher` digests of the installed base are the
/// CURRENT pin.
pub(super) fn is_current(installed: &str) -> bool {
    installed
        .split_whitespace()
        .eq([CURRENT.manifest, CURRENT.launcher])
}
/// A trial of local builds: rebuild its launcher and require the same digests.
fn local_launcher(work: &str, staged: &str) -> Result<()> {
    let out = tempfile::tempdir()?;
    prepare(out.path(), &format!("{ROOT}/original"))?;
    let manifest_hash = sha(out.path().join("manifest"))?;
    let hook = out.path().join("launcher");
    let hook_hash = sha(&hook)?;
    promote_launcher(work, &hook, staged, &manifest_hash, &hook_hash)
}
pub(super) fn promote_launcher(
    work: &str,
    hook: &Path,
    staged: &str,
    manifest_hash: &str,
    hook_hash: &str,
) -> Result<()> {
    push(&[hook.to_owned()], &format!("{ROOT}/{staged}"))?;
    promote(work, staged, manifest_hash, hook_hash)
}
fn promote(work: &str, staged: &str, manifest_hash: &str, hook_hash: &str) -> Result<()> {
    println!(
        "{}",
        checked(format!(
            r###"
cd {ROOT}
test ! -f keep
test ! -e {CONTROL}/result
test ! -e {CONTROL}/returned
test -s {CONTROL}/ready
test ! -e {work}/return.request
test "$(sha256sum original | awk '{{print $1}}')" = {ORIGINAL}
cmp -s original {START}
test "$(sha256sum manifest | awk '{{print $1}}')" = {manifest_hash}
sha256sum -c manifest
test "$(sha256sum {staged} | awk '{{print $1}}')" = {hook_hash}
chmod 700 {staged}
sh -n {staged}
test -f {work}/shutdown.token
{keep_progress}
test ! -e {CONTROL}/returned
cmp -s original {START}
test ! -e {CONTROL}/result
mv {staged} launcher
rm -f next.$$
ln launcher next.$$
: >keep
mv next.$$ {START}
sync
echo PERSISTENT
"###,
            keep_progress = keep_progress(work)
        ))?
    );
    Ok(())
}
pub(super) fn restore() -> Result<()> {
    let signal = if checked(format!(
        "if test -f {CONTROL}/session && test ! -e {CONTROL}/returned; then echo RUN; fi"
    ))? == "RUN"
    {
        format!(": >{}/return.request", session()?)
    } else {
        String::new()
    };
    println!(
        "{}",
        checked(format!(
            r###"
cd {ROOT}
{pin_original}
if ! cmp -s original {START} && ! cmp -s launcher {START}; then
    armed=
    if test ! -L {BASE}/ota && test ! -L {BASE}/ota/dispatcher &&
       test {START} -ef {BASE}/ota/dispatcher; then armed=yes; fi
    for s in {stages}; do if test {START} -ef "$s/switch"; then armed=yes; fi; done
    test -n "$armed"
fi
rm -f keep
rm -f restore.$$
cp -p original restore.$$
{pin_copy}
sync
mv -f restore.$$ {START}
sync
{pin_start}
{signal}
echo OEM_BOOT_RESTORED
"###,
            stages = releases::stages(),
            pin_original = pin("original", ORIGINAL),
            pin_copy = pin("restore.$$", ORIGINAL),
            pin_start = pin(START, ORIGINAL)
        ))?
    );
    Ok(())
}
