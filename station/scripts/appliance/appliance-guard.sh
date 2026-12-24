#!/bin/sh
# Runs asynchronously after the OEM launcher is already back on disk.
# No bootloader or partition changes. Only the matching Rust supervisor can
# acknowledge a physical shutdown. Every other exit returns to the launcher.
set -u
umask 077
ulimit -c 0
root=@CGS_BIN@
start=/data/etc/init.d/start.sh
control=/tmp/air-appliance
test "$PWD" = "$root" && test -d "$control" || exit 2
pm25_io_ok() {
    test -f /usr/bin/io && test -x /usr/bin/io && test ! -L /usr/bin/io &&
        test "$(sha256sum /usr/bin/io | awk '{print $1}')" = c1c63f3c0d1aa31b6d144b55222b7eb8fdccd9986e675e1c34e737c6068c8bdd
}
if test "${1:-}" = --recover-pm25; then
    # The launcher has rechecked its pinned manifest and drained the bundle.
    work=$(cat "$control/session") || exit 10
    case "$work" in /tmp/air-station.??????) ;; *) exit 10;; esac
    case "${work#/tmp/air-station.}" in *[!a-zA-Z0-9]*) exit 10;; esac
    test -d "$work" && test ! -L "$work" && cd "$work" || exit 10
    test -f pm25.armed && test ! -L pm25.armed && test ! -s pm25.armed || exit 10
    test -f pm25.dirty && test ! -L pm25.dirty && pm25_io_ok || exit 10
    "$root/air-service" --appliance-pm25-off &
    cleaner=$!
    n=0
    while test -d "/proc/$cleaner" &&
          test "$(awk '{print $3}' "/proc/$cleaner/stat" 2>/dev/null)" != Z; do
        if test "$n" -ge 5; then
            # Only signal our own live helper. Never wait on stuck kernel I/O.
            if test "$(readlink "/proc/$cleaner/exe")" = "$root/air-service" &&
                test "$(awk '{print $4}' "/proc/$cleaner/stat" 2>/dev/null)" = "$$"; then
                kill -KILL "$cleaner" 2>/dev/null || :
            fi
            exit 10
        fi
        n=$((n+1))
        sleep 1
    done
    wait "$cleaner" && test ! -e pm25.dirty && test ! -L pm25.dirty || exit 10
    exit 0
fi
test -f /data/etc/arm_passed.txt && test -f /data/etc/adb_flag || exit 2
test -f @CGS_HISTORY@ || exit 2
# Only the separate USB-provisioned watcher defines the OTA hooks.
ota_mode=no
if test "${1:-}" = --ota; then
    ota_mode=yes
    ota_bound || exit 2
else
    cmp -s original "$start" || exit 2
fi
co2=$(grep '^co2_type=' /data/etc/setting.ini) || exit 2
scd=/sys/devices/2005e000.i2c/i2c-3/3-0061
case "$co2" in
    co2_type=1|co2_type=2) ;;
    *) exit 2 ;;
esac
co2_ready() {
    if test "$co2" = co2_type=2; then
        test -c /dev/ttyS0 && test ! -e "$scd/scd30_co2"
        return
    fi
    test -f "$scd/name" && test "$(cat "$scd/name")" = co2_scd30 || return 1
    for attr in set_interval triggle_measure ready_status read_data co2; do
        test -f "$scd/scd30_$attr" && test ! -L "$scd/scd30_$attr" || return 1
    done
}

# Keep the hardware checks independent of RTC availability. Only the
# appliance launched below should inherit the result of this boot's read.
unset LOCAL_AIR_RTC_FAILED
rtc_failed=no
hwclock -s -u || rtc_failed=yes
n=0
until co2_ready && test -c /dev/dri/card0 && test -c /dev/input/event0 &&
      test -c /dev/input/event1 && test -e /sys/class/backlight/rk28_bl/actual_brightness &&
      test -e /sys/devices/2005e000.i2c/i2c-3/3-0058/iaq_init &&
      test -e /sys/devices/2005e000.i2c/i2c-3/3-0044/temper_humidy; do
    n=$((n+1))
    test "$n" -lt 30 || exit 3
    sleep 1
done
# Some pidof builds report the OEM helper as miio_client_hel.
for name in SnowApp watchdog.sh air-service air-display miio_client miio_helper \
    miio.sh miio_client_helper_nomqtt.sh miio_client_hel miio_recv_line miio_send_line; do
    if pidof "$name" >/dev/null; then exit 4; fi
done
work=$(mktemp -d /tmp/air-station.XXXXXX) || exit 5
echo "$work" >"$control/session" || exit 5
# Both profiles use UART2. The worker also validates the board wiring.
if pm25_io_ok; then : >"$work/pm25.armed" || exit 5; fi
read -r up rest </proc/uptime
last=${up%.*}
deadline=$((last+100))
boot_deadline=$((last+120))
cycle=0
displayed=0
ready=no
(
    cd "$work" || exit 6
    export LOCAL_AIR_SHUTDOWN_DIR="$work"
    if test "$rtc_failed" = yes; then export LOCAL_AIR_RTC_FAILED=1; fi
    exec "$root/air-service" --appliance
) </dev/null >/dev/null 2>/dev/null &
parent=$!
stamp=$(awk '{print $22}' "/proc/$parent/stat" 2>/dev/null)
alive() {
    test -n "$stamp" && awk -v stamp="$stamp" -v guard="$$" '
        $22 == stamp && $4 == guard && $3 != "Z" {ok=1}
        END {exit !ok}' "/proc/$parent/stat" 2>/dev/null
}

# On subsequent boots, re-arm only after a stable station and confirmed LCD.
# Persistent activation is opt-in. A trial never creates the keep marker.
# Boot PIDs repeat: ln -f replaces a link left by a power loss.
rearm() {
    if test "$ota_mode" = yes; then
        ota_confirm
        return $?
    fi
    test ! -f keep && return 0
    cmp -s original "$start" && test ! -f "$work/return.request" &&
        ln -f launcher "next.$$" && mv -f "next.$$" "$start" && sync
}

usb_restart=no
while alive; do
    sleep 2
    alive || break
    read -r up rest </proc/uptime
    now=${up%.*}
    if test -f "$work/pair.health" && test ! -L "$work/pair.health"; then
        # A snapshot can reach the LCD before the collector finishes saving it.
        # Require a single complete pair and allow up to six 2 s cycles of lag.
        set -- $(awk -F '[= ]' '
            /^cycle=[1-9][0-9]* displayed=[1-9][0-9]*$/ {
                worker=$2; panel=$4
            }
            END {
                if (NR == 1 && panel > 0 && worker >= panel && worker-panel <= 6)
                    print worker, panel
            }' "$work/pair.health" 2>/dev/null)
        if test "$#" = 2 && test "$1" -gt "$cycle" && test "$2" -gt "$displayed"; then
            previous=$displayed
            cycle=$1
            displayed=$2
            deadline=$((now+45))
            if test "$ready" = no && test "$previous" -gt 0 && test "$displayed" -ge 20 &&
                    test -f "$work/shutdown.token" && test ! -e "$work/shutdown.request" &&
                    test ! -e "$work/station.stop" && test ! -e "$work/panel.stop" &&
                    test ! -e "$work/return.request"; then
                rearm || break
                ready=yes
                echo "$displayed" >"$control/ready"
            fi
        fi
    fi
    test "$now" -lt "$deadline" || break
    if test "$ota_mode" = yes; then
        if test "$ready" = no; then
            test "$now" -lt "$boot_deadline" || break
        else
            ota_request
        fi
    elif test "$ready" = yes && test "$usb_restart" = no && test -f "$work/usb.restart" &&
        test ! -L "$work/usb.restart" && test -f keep && test ! -e "$work/return.request" &&
        test @CGS_ROOT@/ota/dispatcher -ef "$start" && test ! -e "$work/shutdown.request" &&
        grep -Eq '^(Charging|Full)$' /sys/class/power_supply/battery/status; then
        # The browser has pinned the dispatcher. Close the running pair using
        # the same one-use supervisor ticket as a normal OTA installation.
        if cp "$work/shutdown.token" "$work/usb.ticket" &&
           ln "$work/usb.ticket" "$work/shutdown.request"; then usb_restart=yes; fi
        rm -f "$work/usb.ticket"
    fi
done
if alive; then
    : >"$work/return.request"
    n=0
    while alive && test "$n" -lt 10; do sleep 1; n=$((n+1)); done
    if alive && test "$(readlink "/proc/$parent/exe")" = "$root/air-service"; then
        kill -KILL "$parent" 2>/dev/null || :
    fi
fi
wait "$parent"
code=$?
echo "$code" >"$control/result"
test "$code" = 0 && test ! -e "$work/return.request" || exit 7
test ! -e "$work/pm25.dirty" && test ! -L "$work/pm25.dirty" || exit 8
# Rust has already checked the private ticket and both exit statuses, and saved
# the history unless the database refused. That must not keep the CGS1 on.
test -f "$work/shutdown.ready" && test ! -L "$work/shutdown.ready" &&
    test "$(wc -c <"$work/shutdown.ready")" -eq 37 || exit 8
sync || exit 8
supply=$(cat /sys/class/power_supply/battery/status) || exit 8
# Flushing writes can take time. A return requested meanwhile wins.
test ! -e "$work/return.request" && test ! -L "$work/return.request" || exit 7
if test "$ota_mode" = yes && test "$ota_restart" = yes && ota_bound && ota_power; then
    ota_reboot || exit 8
elif test "$usb_restart" = yes && test @CGS_ROOT@/ota/dispatcher -ef "$start"; then
    /sbin/reboot || exit 8
else
    case "$supply" in
        Full|Charging) /sbin/reboot charge || exit 8;;
        Discharging) /sbin/poweroff || exit 8;;
        *) exit 8;;
    esac
fi
# If init never completes the requested shutdown, fall back to the OEM.
sleep 30
exit 9
