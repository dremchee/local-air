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
sha256sum {START} {ROOT}/air-display {ROOT}/manifest
"#,
        old_pair = PREVIOUS.pair(),
        old_panel = PREVIOUS.panel(),
    )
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
        "{stage} already exists, check status before staging"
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
