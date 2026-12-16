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
pub fn recover(root: &str) -> String {
    format!(
        r##"boot_id=$(cat /proc/sys/kernel/random/boot_id)
read -r uptime rest </proc/uptime
launcher=$(sha256sum /data/etc/init.d/start.sh) || exit 1
app=$(pidof SnowApp)
watchdog=$(pidof watchdog.sh)
station=$(pidof local-air)
panel=$(pidof air-display)
lock=$(head -1 /tmp/LCK..ttyS0 2>/dev/null)
disarmed=no
test -e {root}/armed || disarmed=yes
pm_disabled=no
grep -qx pm25_enabled=false /data/etc/setting.ini && pm_disabled=yes
uart=no
touch=no
case "$app" in
    ''|*[!0-9]*) ;;
    *)
        for fd in /proc/"$app"/fd/*; do
            case "$(readlink "$fd")" in
                /dev/ttyS0) uart=yes ;;
                /dev/input/event0) touch=yes ;;
            esac
        done ;;
esac
test "$app" = "$(pidof SnowApp)" || exit 1
printf '%s\n' "boot_id=$boot_id" "uptime=$uptime" "launcher=${{launcher%% *}}"      "app=$app" "watchdog=$watchdog" "station=$station" "panel=$panel" "lock=$lock"      "disarmed=$disarmed" "pm_disabled=$pm_disabled" "uart=$uart" "touch=$touch" "##
    )
}
pub fn snapshot(root: &str, panel_status: &str) -> String {
    format!(
        r##"cd {root} || exit 1
cat /proc/sys/kernel/random/boot_id
cat /proc/uptime
sha256sum /data/etc/init.d/start.sh
echo station=$(pidof local-air) app=$(pidof SnowApp) watchdog=$(pidof watchdog.sh) node=$(pidof node){panel_status}
cat guard.log
tail -2 station.log"##
    )
}
pub fn hook(
    directory: &str,
    startup: &str,
    prefix: &str,
    launch: &str,
    mode: &str,
    orphan_check: &str,
) -> String {
    format!(
        r##"#!/bin/sh
air_once=no
if /usr/bin/cmp -s {directory}/original {directory}/armed &&
    /bin/mv {directory}/armed {startup} && /bin/sync; then
    air_once=yes
fi
{prefix}
air_normal_start() {{
{launch}
}}
if test "$air_once" = yes; then
    (
        ( cd {directory} && umask 077 && /bin/sh boot-guard.sh {mode} </dev/null >guard.log 2>&1 ){orphan_check}
        air_normal_start
    ) &
else
    air_normal_start
fi
"##
    )
}
pub fn orphan(directory: &str) -> String {
    format!(
        r##"
        for air_pid in $(pidof local-air) $(pidof air-display); do
            air_exe=$(readlink /proc/$air_pid/exe) || continue
            case "$air_exe" in
                {directory}/local-air|{directory}/air-display)
                    : >{directory}/station.stop
                    while test "$(readlink /proc/$air_pid/exe)" = "$air_exe"; do sleep 1; done
                    ;;
            esac
        done
        rm -f {directory}/station.stop"##
    )
}
pub fn verify(status: &str, mode: &str) -> String {
    format!(
        r##"grep -E 'panel_released=[0-9]+ result={status} ' guard.log
test ! -e station.stop
test -f panel.log
if test {mode} = panel-success; then grep '^end frames=' panel.log; fi
rm panel.log"##
    )
}
pub fn rehearse(temp: &str, digest: &str, mode: &str, outcome: &str, verify: &str) -> String {
    format!(
        r##"cd {temp}
test "$(sha256sum boot-guard.sh | awk '{{print $1}}')" = {digest}
sh -n boot-guard.sh
sh -n {mode}.sh
echo '# dummy launcher' >original
ln original armed
cp {mode}.sh start
: >returned
sh -c '. ./start; wait'
cmp -s original start
test ! -e armed
test "$(wc -l <returned)" -eq 1
grep -F '{outcome}' guard.log
{verify}
sh -c '. ./{mode}.sh; wait'
test "$(wc -l <returned)" -eq 2
cat guard.log"##
    )
}
pub fn preflight(
    previous: &str,
    start: &str,
    original: &str,
    history: &str,
    space: &str,
) -> String {
    format!(
        r##"
test "$(cat /proc/sys/kernel/random/boot_id)" = {previous}
test "$(sha256sum {start} | awk '{{print $1}}')" = {original}
test "$(sha256sum /data/bin/watchdog.sh | awk '{{print $1}}')" = 07b61bb67ff58a97e0f92de5b8bf0a94ca106e27ba3afa50f322817b8896dad7
test "$(sha256sum /data/bin/SnowApp | awk '{{print $1}}')" = 11a35e073b2fb13d459743d0f57c51d21dabcea45d47e2111430dac215fe9598
test -f /data/etc/adb_flag
test -f /data/etc/serial_flag
test -f /data/etc/arm_passed.txt
test -f /data/.cgs1-ha/enabled
test ! -L {start}
test -f {history}
grep -qx pm25_enabled=false /data/etc/setting.ini
grep -qx co2_type=2 /data/etc/setting.ini
grep -Eq '^(Full|Charging)$' /sys/class/power_supply/battery/status
test "$(cat /sys/class/power_supply/battery/capacity)" -ge 50
test "$(pidof SnowApp)" = "$(head -1 /tmp/LCK..ttyS0)"
pidof watchdog.sh >/dev/null
if pidof local-air >/dev/null || pidof air-display >/dev/null; then exit 1; fi
df -k /data | awk 'NR==2 {{ok=($4>{space})}} END{{exit !ok}}'
test ! -e /data/etc/Snow.db-journal
test ! -e /data/etc/Snow.db-wal
"##
    )
}
pub fn install(root: &str, panel: &str, manifest: &str, once: &str, start: &str) -> String {
    format!(
        r##"
cd {root}
chmod 600 previous original once manifest boot-guard.sh
chmod 700 local-air {panel}
test "$(sha256sum manifest | awk '{{print $1}}')" = {manifest}
test "$(sha256sum once | awk '{{print $1}}')" = {once}
sha256sum -c manifest
sh -n once
sh -n boot-guard.sh
./local-air --help | grep -F -- '--station [--duration'
./local-air --device-history | grep '"integrity":"ok"'
ln {start} armed
cmp -s armed original
sync
"##
    )
}
pub fn arm(root: &str, once: &str, start: &str) -> String {
    format!(
        r##"
cd {root}
cmp -s armed original
sha256sum -c manifest
test "$(sha256sum once | awk '{{print $1}}')" = {once}
mv once {start}
sync
echo BOOT_ONCE_ARMED
if ! /sbin/reboot; then mv armed {start}; sync; echo CANCELLED; fi
"##
    )
}
pub fn clean(
    root: &str,
    start: &str,
    original: &str,
    [manifest, guard, station]: [&str; 3],
    verify_panel: &str,
    remove_panel: &str,
) -> String {
    format!(
        r##"
cd {root}
test ! -e armed
test ! -e once
test "$(sha256sum {start} | awk '{{print $1}}')" = {original}
test "$(sha256sum manifest | awk '{{print $1}}')" = {manifest}
sha256sum -c manifest
test "$(sha256sum guard.log | awk '{{print $1}}')" = {guard}
test "$(sha256sum station.log | awk '{{print $1}}')" = {station}
test "$(pidof SnowApp)" = "$(head -1 /tmp/LCK..ttyS0)"
pidof watchdog.sh >/dev/null
if pidof local-air >/dev/null || pidof air-display >/dev/null; then exit 1; fi
{verify_panel}
rm guard.log station.log boot-guard.sh local-air manifest original previous {remove_panel}
cd ..
rmdir {root}
sync
echo CLEAN
"##
    )
}

#[test]
fn boot_shell_syntax_and_adb_budget() -> anyhow::Result<()> {
    use cgs1_appliance::{ORIGINAL, START};
    use device_paths::{BOOT, HISTORY};
    use std::process::Command;

    // Parse only. None of the hooks or commands below may run on the host.
    let boot_id = "00000000-0000-4000-8000-000000000002";
    let hash = "a".repeat(64);
    let tmp = "/tmp/air-once.abcdef";
    let mode = "panel-success";
    let checks = preflight(boot_id, START, ORIGINAL, HISTORY, "1234567");
    let stage = install(BOOT, "air-display", &hash, &hash, START);
    let final_step = arm(BOOT, &hash, START);
    let verify_panel = super::pin("panel.log", &hash);
    let directory = super::private_directory().tempdir()?;
    let path = directory.path().join("script.sh");
    for script in [
        LOG.to_string(),
        recover(BOOT),
        snapshot(BOOT, " panel=$(pidof air-display)"),
        stats("/tmp/air-station.abcdef", "9999 9998 9997"),
        format!("{checks}{stage}"),
        format!("set -e\n{checks}{final_step}"),
        clean(
            BOOT,
            START,
            ORIGINAL,
            [&hash, &hash, &hash],
            &verify_panel,
            "air-display panel.log",
        ),
        rehearse(tmp, &hash, mode, "result=0 reason=exit", &verify("0", mode)),
    ] {
        assert!(script.len() + 64 < 4096);
        std::fs::write(&path, script)?;
        assert!(Command::new("sh").arg("-n").arg(&path).status()?.success());
    }
    Ok(())
}
