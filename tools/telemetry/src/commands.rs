//! Fixed shell fragments used remotely. Callers validate all device-supplied substitutions.
pub const LOG: &str = r##"
set -e
work=$(cat /tmp/air-appliance/session)
echo "$work" | grep -Eq '^/tmp/air-station\.[a-zA-Z0-9]{6}$'
test -f /tmp/air-appliance/ready && test ! -f /tmp/air-appliance/result || exit 1
cd "$work"
read_file() {
    if test -f "$1" && test ! -L "$1"; then head -c 4096 "$1"; else echo -; fi
}
echo "${work##*.}"
version=$(read_file panel.version)
echo "$version"
echo "$(read_file panel.health)"
for endpoint in health v1/state; do
    curl --noproxy '*' -fsS -m 2 "http://127.0.0.1:18787/$endpoint"
    echo
done
read_file panel.events
test "$version" = "$(read_file panel.version)"
"##;
pub fn stats(work: &str, ids: &str) -> String {
    format!(
        r##"
cat /proc/uptime
cat {work}/panel.health
for p in {ids}; do
    awk '{{print $1, $22, $14 + $15}}' /proc/"$p"/stat
    awk '/^VmRSS:/ {{r=$2}} /^VmHWM:/ {{h=$2}} /^voluntary_ctxt_switches:/ {{v=$2}}
         /^nonvoluntary_ctxt_switches:/ {{n=$2}} END {{print r,h,v,n}}' /proc/"$p"/status
    awk '/^Pss:/ {{s+=$2}} END {{print s+0}}' /proc/"$p"/smaps
done
awk '/^Mali mem usage:/ {{print $4}}' /sys/kernel/debug/mali/gpu_memory
cat /sys/class/backlight/rk28_bl/actual_brightness
cat /sys/power/autosleep
awk '/^success:/ {{print $2}}' /sys/kernel/debug/suspend_stats
"##
    )
}
#[test]
fn shell_syntax_and_adb_budget() -> anyhow::Result<()> {
    use std::process::Command;

    // Parse only. None of the commands below may run on the host.
    let directory = super::private_directory().tempdir()?;
    let path = directory.path().join("script.sh");
    for script in [
        LOG.to_string(),
        stats("/tmp/air-station.abcdef", "9999 9998 9997"),
    ] {
        assert!(script.len() + 64 < 4096);
        std::fs::write(&path, script)?;
        assert!(Command::new("sh").arg("-n").arg(&path).status()?.success());
    }
    Ok(())
}
