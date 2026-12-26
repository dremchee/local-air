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

// Verified digests live in pins.txt; build.rs turns them into CURRENT_PIN,
// PREVIOUS_PIN and ARCHIVED_BASES (old bases for offline inspection only).
struct Pin {
    manifest: &'static str,
    launcher: &'static str,
}

include!(concat!(env!("OUT_DIR"), "/pins.rs"));

pub(super) const CURRENT: Base = Base {
    manifest: CURRENT_PIN.manifest,
    launcher: CURRENT_PIN.launcher,
    panel: device_paths::PANEL_STAGE,
    pair: device_paths::PAIR_STAGE,
};

pub(super) const PREVIOUS: Base = Base {
    manifest: PREVIOUS_PIN.manifest,
    launcher: PREVIOUS_PIN.launcher,
    panel: "pending-panel",
    pair: "pending-pair",
};

const fn archived(pin: Pin) -> Base {
    Base {
        manifest: pin.manifest,
        launcher: pin.launcher,
        ..CURRENT
    }
}

// Identify a boot by the linked switch, never by an abandoned next directory.
pub(super) fn boot_status() -> String {
    format!(
        r#"
next_manifest=
next=
if test -f {ROOT}/original && cmp -s {START} {ROOT}/launcher; then
    next=appliance
    next_manifest={ROOT}/manifest
elif test ! -L {BASE}/ota && test ! -L {BASE}/ota/dispatcher &&
    test {START} -ef {BASE}/ota/dispatcher; then
    next=ota
    next_manifest={ROOT}/manifest
    if test -f {BASE}/ota/disabled; then
        next=stock
        if test -f {CONTROL}/recovery; then next=recovery; fi
        next_manifest=
    fi
    if test -f {BASE}/ota/install; then next=ota-trial; next_manifest={BASE}/ota/ready/manifest; fi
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
if test -d {old_pair}/previous; then echo retained={old_pair_name}/previous; fi
if test -d {old_panel}/next; then echo legacy={old_panel_name}/next; fi
{leftovers}
sha256sum {START} {ROOT}/air-display {ROOT}/manifest
"#,
        old_pair_name = PREVIOUS.pair,
        old_panel_name = PREVIOUS.panel,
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

/// Check the entire base before unlinking anything. A flash trial can leave
/// a copy of the panel in its hash-named slot even after a successful switch.
/// Explicitly check errors because cleanup also runs in shell `||` lists.
pub(super) fn base_remover() -> &'static str {
    r#"check_base() (
    test -d "$1" && test ! -L "$1" && cd "$1" || exit 1
    for f in * .[!.]* ..?*; do
        test ! -L "$f" || exit 1
        test -e "$f" || continue
        case "$f" in
            panels) test -d panels || exit 1; continue ;;
            original|air-service|air-display|local-air|appliance-guard.sh|manifest|launcher|keep) ;;
            restore.*|next.*|cancel.*|pending.*) case ${f#*.} in ''|*[!0-9]*) exit 1;; esac ;;
            promotion.??????) case ${f#*.} in *[!a-zA-Z0-9]*) exit 1;; esac ;;
            *) exit 1 ;;
        esac
        test -f "$f" || exit 1
    done
    for p in panels/* panels/.[!.]* panels/..?*; do
        test ! -L "$p" || exit 1
        test -e "$p" || continue
        test -d "$p" || exit 1
        for f in "$p"/* "$p"/.[!.]* "$p"/..?*; do
            test ! -L "$f" || exit 1
            test -e "$f" || continue
            test "$f" = "$p/air-display" && test -f "$f" &&
                test "$(sha256sum "$f" | awk '{print $1}')" = "${p#panels/}" || exit 1
        done
    done
)
drop_base() (
    cd "$1" || exit 1
    if test -d panels; then
        for p in panels/* panels/.[!.]* panels/..?*; do
            test -d "$p" || continue
            rm -f "$p/air-display" && rmdir "$p" || exit 1
        done
        rmdir panels || exit 1
    fi
    rm -f original air-service air-display local-air appliance-guard.sh manifest launcher keep restore.* next.* cancel.* pending.* promotion.* &&
        cd / && rmdir "$1"
)
"#
}

/// Validate the stage and both bases before starting removal.
fn remover() -> String {
    format!(
        r#"{base}remove() (
    test -d "$1" && test ! -L "$1" && cd "$1" || exit 1
    for f in * .[!.]* ..?*; do
        test ! -L "$f" || exit 1
        test -e "$f" || continue
        case "$f" in
            next|previous) check_base "$f" && test ! {START} -ef "$f/launcher" || exit 1; continue ;;
            switch|original|launcher|manifest|air-display|pending) ;;
            restore.??????) case ${{f#*.}} in *[!a-zA-Z0-9]*) exit 1;; esac ;;
            *) exit 1 ;;
        esac
        test -f "$f" && test ! {START} -ef "$f" || exit 1
    done
    for sub in next previous; do
        if test -d $sub; then
            drop_base "$1/$sub" || exit 1
        fi
    done
    rm -f switch original launcher manifest air-display pending restore.* &&
        cd / && rmdir "$1"
)
"#,
        base = base_remover()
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

/// The manifest covers the programs, but not the launcher. Cancellation
/// requires a host-pinned pair. After a successful switch, prune can also
/// check both hashes against the retained switch before pins are updated.
fn verified_base(after_switch: bool) -> String {
    let fallback = if after_switch {
        r#"matched=
        for s in $stages; do
            if test -d "$s/previous" && test ! -e "$s/next" &&
                test ! -L "$s" && test -f "$s/switch" && test ! -L "$s/switch" &&
                grep -Fq 'valid "$next" '"$m $l;" "$s/switch"; then matched=yes; fi
        done
        test -n "$matched""#
    } else {
        "exit 1"
    };
    format!(
        r#"
cd {ROOT}
test ! -L {START}
test -f launcher && test -x launcher && test ! -L launcher || exit 1
test -f manifest && test ! -L manifest || exit 1
{original}
m=$(sha256sum manifest | awk '{{print $1}}')
l=$(sha256sum launcher | awk '{{print $1}}')
case "$m $l" in
    "{m} {l}"|"{old_m} {old_l}") ;;
    *) {fallback} ;;
esac
sha256sum -c manifest >/dev/null
"#,
        original = pin("original", ORIGINAL),
        m = CURRENT.manifest,
        l = CURRENT.launcher,
        old_m = PREVIOUS.manifest,
        old_l = PREVIOUS.launcher,
    )
}

/// Remove stages kept only for an earlier successful switch. Requires the
/// verified base to be the boot target, so no switch can still need them.
pub(super) fn prune() -> Result<()> {
    let report = checked(
        exclusive()
            + &format!(
                r#"
stages="{stages}"
{verified}
test launcher -ef {START}
{remove}
for s in $stages; do
    if test -d "$s/previous" && test ! -d "$s/next"; then
        remove "$s"
        echo "removed=$s"
    fi
done
df -k /data | awk 'NR==2 {{print "free_kib=" $4}}'
"#,
                verified = verified_base(true),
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
{verified}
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
                verified = verified_base(false),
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
        (cd "$p" && test -x launcher && {{ test -x air-service || test -x local-air; }} && sha256sum -c manifest >/dev/null); then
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

/// Print the hashes of the installed base for a manual update of pins.txt.
/// Nothing is trusted or written: the owner reviews and commits them.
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
        Some((name, _)) => println!("Installed base matches {name} in tools/appliance/pins.txt."),
        None => println!(
            "Installed base is not pinned. After checking the device, review and replace the \
             pin lines of tools/appliance/pins.txt with:\n{}",
            rotated_pins(&manifest, &launcher)
        ),
    }
    Ok(())
}

/// The pin lines after a new base: it becomes current, the replaced current
/// joins the archived bases and the legacy previous base stays as it is.
fn rotated_pins(manifest: &str, launcher: &str) -> String {
    let line =
        |role: &str, manifest: &str, launcher: &str| format!("{role:<10} {manifest} {launcher}");
    let mut lines = vec![
        line("current", manifest, launcher),
        line("previous", PREVIOUS.manifest, PREVIOUS.launcher),
        line("archived", CURRENT.manifest, CURRENT.launcher),
    ];
    // ARCHIVED_BASES ends with PREVIOUS, which is already listed above.
    lines.extend(
        ARCHIVED_BASES[..ARCHIVED_BASES.len() - 1]
            .iter()
            .map(|b| line("archived", b.manifest, b.launcher)),
    );
    lines.join("\n")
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pins_file_drives_the_bases() {
        let text = include_str!("../pins.txt");
        let pinned = |role: &str| {
            text.lines()
                .filter(|l| l.split_whitespace().next() == Some(role))
                .map(|l| l.split_whitespace().skip(1).collect::<Vec<_>>())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            pinned("current"),
            [vec![CURRENT.manifest, CURRENT.launcher]]
        );
        assert_eq!(
            pinned("previous"),
            [vec![PREVIOUS.manifest, PREVIOUS.launcher]]
        );
        let archived: Vec<_> = ARCHIVED_BASES
            .iter()
            .map(|b| vec![b.manifest, b.launcher])
            .collect();
        let mut expected = pinned("archived");
        expected.push(vec![PREVIOUS.manifest, PREVIOUS.launcher]);
        assert_eq!(archived, expected);
        assert!(ARCHIVED_BASES[..ARCHIVED_BASES.len() - 1]
            .iter()
            .all(|b| b.pair() == CURRENT.pair()));
    }

    #[test]
    fn rotation_archives_the_replaced_base_and_keeps_previous() {
        let new = "a".repeat(64);
        let rotated = rotated_pins(&new, &new);
        let lines: Vec<Vec<&str>> = rotated
            .lines()
            .map(|l| l.split_whitespace().collect())
            .collect();
        assert_eq!(lines[0], ["current", new.as_str(), new.as_str()]);
        assert_eq!(lines[1], ["previous", PREVIOUS.manifest, PREVIOUS.launcher]);
        assert_eq!(lines[2], ["archived", CURRENT.manifest, CURRENT.launcher]);
        // Every base stays inspectable and the legacy previous is listed once.
        assert_eq!(lines.len(), 2 + ARCHIVED_BASES.len());
        assert_eq!(rotated.matches(PREVIOUS.manifest).count(), 1);
    }
}
