//! Host-side pins for the development CGS1. Never learn a trusted base from USB.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct Base {
    pub manifest: &'static str,
    pub launcher: &'static str,
    panel: &'static str,
    pair: &'static str,
}

impl Base {
    pub fn panel(self) -> String {
        format!("{UPDATES}/{}", self.panel)
    }
    pub fn pair(self) -> String {
        format!("{UPDATES}/{}", self.pair)
    }
}

// Both releases have the dashboard OEM pair. A stock USB installation has a
// different original and must never pass the development update preflight.
pub(super) const CURRENT: Base = Base {
    manifest: "abcc367ca3eea4ce064d5e74f97a19d79278abe933fe96fe7f197377d7124eef",
    launcher: "04166fb828c5cf601cc403873ad36302a708482dfe3720583940d0503e2d4ce8",
    panel: "pending-panel",
    pair: "pending-pair",
};

pub(super) const PREVIOUS: Base = Base {
    manifest: "995fe156a30af2bd7e43601a29305b5f5e29eb1d682674270dfa3719d4ff1578",
    launcher: "928a05a62390b3f7d4d7604718555ba125c08989ef04f8a4a6745acfd848666a",
    panel: "upgrade-04",
    pair: "upgrade-05",
};

// Identify a boot by the linked switch, never by an abandoned next directory.
pub(super) fn boot_status() -> String {
    format!(
        r#"
next_manifest=
next=
if test -f {ROOT}/original && cmp -s {START} {ROOT}/launcher; then
    next=appliance
    next_manifest={ROOT}/manifest
else
    for stage in {pair} {panel} {legacy_pair} {legacy_panel} {UPDATES}/upgrade-03; do
        if test ! -L "$stage" && test -f "$stage/switch" && test ! -L "$stage/switch" && test {START} -ef "$stage/switch"; then
            case "$stage" in
                {panel}|{legacy_panel}) next=promotion ;;
                *) next=upgrade ;;
            esac
            next_manifest=$stage/next/manifest
            break
        fi
    done
    if test -z "$next"; then
        case "$(sha256sum {START} | awk '{{print $1}}')" in
            {ORIGINAL}|{stock}) next=stock ;;
            *) echo next=unknown; exit 1 ;;
        esac
    fi
fi
echo next=$next
"#,
        panel = CURRENT.panel(),
        pair = CURRENT.pair(),
        legacy_panel = PREVIOUS.panel(),
        legacy_pair = PREVIOUS.pair(),
        stock = usb::STOCK,
    )
}

pub(super) fn stage_report(stage: &str) -> String {
    let boot = boot_status();
    format!(
        r#"{boot}
if test -L {stage}; then exit 1
elif test -d {stage}/previous; then echo previous=retained
elif test -d {stage}/next; then echo staged=yes
else echo staged=no; fi
if test -d {old_pair}/previous; then echo retained=upgrade-05/previous; fi
if test -d {old_panel}/next; then echo legacy=upgrade-04/next; fi
{leftovers}
sha256sum {START} {ROOT}/air-display {ROOT}/manifest
"#,
        old_pair = PREVIOUS.pair(),
        old_panel = PREVIOUS.panel(),
        leftovers = for_leftovers("echo leftover=$d"),
    )
}

/// Every stage directory a current or earlier tool may have created.
pub(super) fn stages() -> String {
    [
        CURRENT.pair(),
        CURRENT.panel(),
        PREVIOUS.pair(),
        PREVIOUS.panel(),
    ]
    .join(" ")
}

/// Run `body` for each temporary copy an interrupted transfer can leave on
/// /data: `mktemp` directories, `.incoming` and their `.old` retirements.
fn for_leftovers(body: &str) -> String {
    format!(
        r#"for s in {stages}; do
    for d in "$s".incoming "$s".incoming.old "$s".?????? "$s".??????.old; do
        if test -e "$d" || test -L "$d"; then {body}; fi
    done
done"#,
        stages = stages()
    )
}

/// Refuse while another updater holds the base or a panel transfer runs.
fn exclusive() -> String {
    format!(
        r#"exec 8<{ROOT}/launcher
flock -n 8
if test -f {CONTROL}/session; then
    w=$(cat {CONTROL}/session)
    test ! -e "$w/panel.lock"
fi
"#
    )
}

/// Shell function deleting one release directory by known names only.
/// Anything unexpected makes `rmdir` fail and is left for inspection.
fn remover() -> String {
    format!(
        r#"remove() (
    test -d "$1" && test ! -L "$1" || exit 1
    for f in switch launcher next/switch next/launcher; do
        test ! {START} -ef "$1/$f" || exit 1
    done
    cd "$1" || exit 1
    for sub in next previous; do
        if test -d $sub && test ! -L $sub; then
            (cd $sub && rm -f original local-air air-display appliance-guard.sh manifest launcher keep restore.* next.* cancel.* pending.* promotion.*)
            for p in $sub/panels/*; do if test -d "$p" && test ! -L "$p"; then rmdir "$p"; fi; done
            if test -d $sub/panels && test ! -L $sub/panels; then rmdir $sub/panels; fi
            rmdir $sub
        fi
    done
    rm -f switch original launcher manifest air-display pending restore.*
    cd / && rmdir "$1"
)
"#
    )
}

pub(super) fn cleanup() -> Result<()> {
    let report = checked(
        exclusive()
            + &remover()
            + &for_leftovers(
                r#"remove "$d" || { echo "kept=$d"; ls -la "$d"; exit 1; }; echo "removed=$d""#,
            )
            + "\ndf -k /data | awk 'NR==2 {print \"free_kib=\" $4}'",
    )
    .context("a leftover directory has unexpected contents, inspect it before removing")?;
    println!("{report}");
    Ok(())
}

/// Remove stages kept only for an earlier successful switch. Requires the
/// verified base to be the boot target, so no switch can still need them.
pub(super) fn prune() -> Result<()> {
    let report = checked(
        exclusive()
            + &format!(
                r#"
cd {ROOT}
test ! -L {START}
test launcher -ef {START}
test -f launcher && test ! -L launcher
{pin_original}
sha256sum -c manifest >/dev/null
{remove}
for s in {stages}; do
    if test -d "$s/previous" && test ! -d "$s/next"; then
        remove "$s"
        echo "removed=$s"
    fi
done
df -k /data | awk 'NR==2 {{print "free_kib=" $4}}'
"#,
                pin_original = pin("original", ORIGINAL),
                remove = remover(),
                stages = stages()
            ),
    )?;
    println!("{report}");
    Ok(())
}

/// Return the boot link from an armed switch to the installed base. Works on
/// a stopped or degraded station: the base launcher re-checks everything.
pub(super) fn disarm(kind: &str) -> Result<()> {
    let candidates = match kind {
        "pair" => [CURRENT.pair(), PREVIOUS.pair()],
        _ => [CURRENT.panel(), PREVIOUS.panel()],
    }
    .join(" ");
    let report = checked(
        exclusive()
            + &format!(
                r#"
cd {ROOT}
test ! -L {START}
test -f launcher && test ! -L launcher
{pin_original}
sha256sum -c manifest >/dev/null
armed=
for s in {candidates}; do
    if test ! -L "$s" && test -f "$s/switch" && test ! -L "$s/switch" && test {START} -ef "$s/switch"; then
        armed=$s
    fi
done
test -n "$armed"
rm -f cancel.$$
ln launcher cancel.$$
mv -f cancel.$$ {START}
sync
test launcher -ef {START}
echo "CANCELLED $armed"
"#,
                pin_original = pin("original", ORIGINAL),
            ),
    )
    .with_context(|| format!("no {kind} switch is armed over a verified base"))?;
    println!("{report}");
    Ok(())
}

/// Power loss between the two renames of a switch leaves OEM startup and no
/// base. Put the retained base back; re-enable autostart separately.
pub(super) fn recover() -> Result<()> {
    let report = checked(format!(
        r#"
if test -f {CONTROL}/session; then exit 1; fi
test ! -e {ROOT}
test ! -L {ROOT}
test ! -L {START}
test "$(sha256sum {START} | awk '{{print $1}}')" = {ORIGINAL}
found=
for s in {stages}; do
    p=$s/previous
    if test -d "$p" && test ! -L "$p" && test -d "$s/next" && test -z "$(find "$p" -type l)" &&
        (cd "$p" && test -x launcher && test -x local-air && sha256sum -c manifest >/dev/null); then
        test -z "$found"
        found=$p
    fi
done
test -n "$found"
mv "$found" {ROOT}
sync
echo "RECOVERED $found"
"#,
        stages = stages()
    ))
    .context("recovery needs OEM startup, no base and exactly one verified previous base")?;
    println!("{report}");
    println!("Base restored. Check it with appliance verify, then re-enable autostart.");
    Ok(())
}

/// Print the hashes of the installed base for a manual update of the pins
/// above. Nothing is trusted or written: the owner reviews and commits them.
pub(super) fn pins() -> Result<()> {
    let report = checked(format!(
        r#"
cd {ROOT}
test ! -L {START}
test launcher -ef {START}
test -f launcher && test ! -L launcher
{pin_original}
sha256sum -c manifest >/dev/null
sha256sum manifest launcher | awk '{{print $2 "=" $1}}'
"#,
        pin_original = pin("original", ORIGINAL)
    ))
    .context("pins need autostart from a verified base (start.sh linked to launcher)")?;
    let value = |name: &str| {
        report
            .lines()
            .find_map(|l| l.strip_prefix(&format!("{name}=")))
            .filter(|v| valid_digest(v))
            .map(str::to_owned)
            .with_context(|| format!("unexpected {name} digest"))
    };
    let (manifest, launcher) = (value("manifest")?, value("launcher")?);
    let known = [("CURRENT", CURRENT), ("PREVIOUS", PREVIOUS)]
        .into_iter()
        .find(|(_, b)| b.manifest == manifest && b.launcher == launcher);
    match known {
        Some((name, _)) => println!("Installed base matches {name} in releases.rs."),
        None => println!(
            "Installed base is not pinned. After checking the device, review and set in \
             tools/appliance/src/releases.rs:\n    manifest: \"{manifest}\",\n    launcher: \"{launcher}\","
        ),
    }
    Ok(())
}

/// Check the same strict free-space floor as the staging script, before
/// uploading the inode probe. Only the device can report its current capacity.
pub(super) fn check_capacity(stage: &str, floor: u64) -> Result<()> {
    let report = checked(format!(
        r#"
if test -e {stage} || test -L {stage}; then echo occupied
else df -k /data | awk 'NR==2 {{print $4}}'; fi
"#
    ))?;
    ensure!(
        report != "occupied",
        "{stage} already exists, check status; appliance-upgrade prune removes a retained previous base"
    );
    let free: u64 = report.parse().context("unexpected /data free space")?;
    ensure!(
        free > floor,
        "insufficient /data space: {free} KiB available, {} KiB required including reserve, short by {} KiB",
        floor + 1,
        floor + 1 - free
    );
    Ok(())
}

pub(super) fn stage_status(stage: &str) -> Result<()> {
    println!("{}", checked(stage_report(stage))?);
    Ok(())
}
