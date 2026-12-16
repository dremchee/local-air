#!/bin/sh
# The hook has restored start.sh. It may start OEM only once both children exit.
set -u
umask 077
ulimit -c 0
mode=${1:-}
log() { read -r up rest </proc/uptime; echo "$up $*"; }
start_time() { awk '{print $22}' "/proc/$1/stat" 2>/dev/null; }
alive() {
    test -n "$2" && awk -v stamp="$2" -v parent="$$" '
        $22 == stamp && $4 == parent && $3 != "Z" {ok=1}
        END {exit !ok}' "/proc/$1/stat" 2>/dev/null
}
terminate() {
    if alive "$1" "$2"; then
        log "stopping=$1 reason=$reason"
        kill -TERM "$1" 2>/dev/null || :
        sleep 1
        if alive "$1" "$2"; then kill -KILL "$1" 2>/dev/null || :; fi
    fi
}
busy() { pidof SnowApp >/dev/null || pidof watchdog.sh >/dev/null; }
power() { grep -Eq '^(Charging|Full)$' /sys/class/power_supply/battery/status; }
panel_ready() {
    test -c /dev/dri/card0 && test -c /dev/input/event0 &&
        test "$(cat /sys/class/backlight/rk28_bl/actual_brightness)" -gt 0
}
trial=no
panel=no
case "$mode" in
    boot|boot-panel)
        trial=yes
        test "$PWD" = @CGS_BOOT@ || exit 2
        test ! -e armed && test ! -e station.stop || exit 3
        cmp -s original /data/etc/init.d/start.sh || exit 4
        sha256sum -c manifest || exit 5
        test "$(cat previous)" != "$(cat /proc/sys/kernel/random/boot_id)" || exit 6
        if test "$mode" = boot-panel; then
            grep -Eq '^[0-9a-f]{64}  air-display$' manifest && test -x air-display || exit 5
            panel=yes
        fi
        log "restored=yes boot_id=$(cat /proc/sys/kernel/random/boot_id) rtc=$(date +%s)"
        n=0
        until test -c /dev/ttyS0 && test -e /sys/devices/2005e000.i2c/i2c-3/3-0058/iaq_init &&
              test -e /sys/devices/2005e000.i2c/i2c-3/3-0044/temper_humidy &&
              test -e /sys/class/backlight/rk28_bl/actual_brightness && power &&
              { test "$panel" = no || panel_ready; }; do
            n=$((n+1))
            test "$n" -le 20 || { log hardware_timeout; exit 7; }
            sleep 1
        done
        if busy || pidof local-air >/dev/null || pidof air-display >/dev/null; then
            log device_busy; exit 8
        fi
        grep -qx pm25_enabled=false /data/etc/setting.ini || exit 9
        log "before_station snowapp=absent watchdog=absent"
        set -- ./local-air --station --duration 120 --port 18787
        first=45; gap=10; limit=165;;
    stall)
        set -- /bin/sh -c 'echo "heartbeat 1"; exec sleep 30'
        first=4; gap=2; limit=6;;
    failure)
        set -- /bin/sh -c 'exit 42'
        first=4; gap=2; limit=6;;
    success)
        set -- /bin/sh -c 'echo "heartbeat 1"; sleep 1; echo "heartbeat 2"'
        first=4; gap=3; limit=6;;
    panel-success|panel-failure|panel-stall|panel-silent|worker-stall)
        panel=yes
        # The rehearsal never starts a real binary or opens a device node.
        set -- /bin/sh -c '
            echo "heartbeat 1"
            if test "$1" = worker-stall; then exec sleep 30; fi
            n=1
            while test "$n" -lt 6 && test ! -f station.stop; do
                sleep 1; n=$((n+1)); echo "heartbeat $n"
            done' sh "$mode"
        first=4; gap=3; limit=11;;
    *) exit 2;;
esac
root=$PWD
guard=$$
guard_stamp=$(start_time "$guard")
test -n "$guard_stamp" || exit 11
panel_pid=
panel_last=0
if test "$panel" = yes; then
    work=$(mktemp -d /tmp/air-boot.XXXXXX) || exit 11
fi
launch_panel() {
    if test "$trial" = yes; then
        set -- "$root/air-display" --boot-panel "$guard" "$guard_stamp" "$pid" "$stamp"
        panel_deadline=$((now+12))
    else
        set -- /bin/sh -c '
            case "$1" in
                panel-failure) exit 42;;
                panel-silent) exec sleep 30;;
                panel-stall) echo "panel_heartbeat 1"; trap "" TERM; exec sleep 30;;
            esac
            n=0
            while test ! -f panel.stop; do
                n=$((n+1)); echo "panel_heartbeat $n"; sleep 1
            done
            echo "end frames=$n"' sh "$mode"
        panel_deadline=$((now+3))
    fi
    (cd "$work" && exec "$@") </dev/null >panel.log 2>&1 &
    panel_pid=$!
    panel_stamp=$(start_time "$panel_pid")
    log "panel_pid=$panel_pid stamp=$panel_stamp"
}
read -r up rest </proc/uptime
begin=${up%.*}
deadline=$((begin+first))
hard=$((begin+limit))
last=0
reason=exit
LOCAL_AIR_SUPERVISED=1 "$@" </dev/null >station.log 2>&1 &
pid=$!
stamp=$(start_time "$pid")
log "station_pid=$pid stamp=$stamp"
while alive "$pid" "$stamp"; do
    sleep 1
    alive "$pid" "$stamp" || break
    read -r up rest </proc/uptime
    now=${up%.*}
    current=$(awk '/^heartbeat [0-9]+$/ {n=$2} END {print n+0}' station.log)
    if test "$current" -gt "$last"; then
        last=$current
        deadline=$((now+gap))
    fi
    if test "$now" -ge "$hard"; then reason=deadline; break; fi
    if test "$now" -ge "$deadline"; then reason=stalled; break; fi
    if test "$trial" = yes && { busy || ! power; }; then reason=interrupted; break; fi
    if test "$panel" = yes && test "$last" -gt 0; then
        if test -z "$panel_pid"; then
            launch_panel
        elif ! alive "$panel_pid" "$panel_stamp"; then
            alive "$pid" "$stamp" && reason=panel_exited
            break
        fi
        shown=$(awk '/^panel_heartbeat [0-9]+$/ {n=$2} END {print n+0}' panel.log)
        if test "$shown" -gt "$panel_last"; then
            panel_last=$shown
            panel_deadline=$((now+gap))
        fi
        if test "$now" -ge "$panel_deadline"; then reason=panel_stalled; break; fi
    fi
done
# Give a responsive worker the opportunity to checkpoint while stopping the LCD.
case "$reason" in panel_*) : >station.stop;; esac
if test -n "$panel_pid"; then
    : >"$work/panel.stop"
    n=0
    while alive "$panel_pid" "$panel_stamp" && test "$n" -lt 2; do
        sleep 1; n=$((n+1))
    done
    terminate "$panel_pid" "$panel_stamp"
    wait "$panel_pid"
    panel_code=$?
    log "panel_released=$panel_pid result=$panel_code samples=$panel_last"
    if test "$reason" = exit && { test "$panel_code" -ne 0 || test "$panel_last" -eq 0; }; then
        reason=panel_failed
    fi
    rm -f "$work/panel.stop"
elif test "$panel" = yes && test "$reason" = exit; then
    reason=no_panel
fi
if test "$panel" = yes; then rmdir "$work" || log work_not_empty; fi
case "$reason" in
    panel_*)
        n=0
        while alive "$pid" "$stamp" && test "$n" -lt 4; do sleep 1; n=$((n+1)); done;;
esac
if test "$reason" != exit; then terminate "$pid" "$stamp"; fi
wait "$pid"
code=$?
rm -f station.stop
log "released=$pid result=$code reason=$reason"
test "$reason" = exit || exit 10
exit "$code"
