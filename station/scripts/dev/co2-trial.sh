#!/bin/sh
# CGS1 / BusyBox. Start once in a new private directory with setsid.
# No actions on the device services in rehearsal modes.
set -eu
umask 077
ulimit -c 0
unset LOCAL_AIR_PM25_GUARD LOCAL_AIR_BATTERY_TRIAL
battery_trial=false
mode=${1:-}
seconds=0
trial=$mode
case "$trial" in
    dev) test "$#" = 1 || exit 2; mode=live;;
    dev-battery) test "$#" = 1 || exit 2; battery_trial=true; trial=dev; mode=live;;
esac
if test "$mode" = record || test "$mode" = station || test "$mode" = stream || test "$mode" = panel; then
    seconds=${2:-}
    case "$seconds" in ''|0*|*[!0-9]*) exit 2;; esac
    test "$seconds" -ge 60 && test "$seconds" -le 3600 || exit 2
    if test "$trial" = panel; then test "$seconds" = 120 || exit 2; fi
    mode=live
fi
stamp() { awk '{print $22}' "/proc/$1/stat" 2>/dev/null; }
state() { awk '{print $3}' "/proc/$1/stat" 2>/dev/null; }
same() { test -n "$2" && test "$(stamp "$1")" = "$2"; }
log() { read -r up rest </proc/uptime; echo "$up $*" || :; }
single() { case "$1" in ''|*[!0-9]*|0|1) exit 2;; esac; }
owns() {
    for fd in /proc/"$1"/fd/*; do
        if test "$(readlink "$fd" 2>/dev/null)" = "$2"; then return 0; fi
    done
    return 1
}

verify_return() {
    single "$app"
    single "$wd"
    n=0
    until new=$(pidof SnowApp) && test "$new" != "$app" &&
        test "$(head -1 /tmp/LCK..ttyS0)" = "$new" &&
        owns "$new" /dev/ttyS0 && owns "$new" /dev/input/event0; do
        n=$((n+1)); test "$n" -lt 20 || exit 9; sleep 1
    done
    single "$new"
    same "$wd" "$wd_start"
    test "$(state "$wd")" != T
    test "$(readlink /proc/"$new"/exe)" = /data/bin/SnowApp
    # PM2.5 disabled at launch does not require an open ttyS2.
    grep -qx 'pm25_enabled=false' /data/etc/setting.ini
    test "$(awk '{print $4}' /proc/"$new"/stat)" = "$wd"
    new_start=$(stamp "$new")
    return_app_running() {
        same "$new" "$new_start" || return 1
        case "$(state "$new")" in ''|T|Z|X) return 1;; esac
    }
    display_uptime() {
        read -r up rest 2>/dev/null </proc/uptime || return 1
        case "$up" in *.[0-9][0-9]) ;; *) return 1;; esac
        case "${up%.*}" in ''|*[!0-9]*) return 1;; esac
        display_now=$((${up%.*}*100 + 1${up#*.} - 100))
    }
    display_has_time() {
        display_uptime && test "$display_now" -lt "$display_deadline"
    }
    # SnowApp owns both ports again. Probe only after watchdog recovery, with
    # no writes to the framebuffer, backlight, input or system settings.
    probe_display() {
        probes=$((probes+1))
        ./air-display "$1" 8>&- 9>&- >"$probe_file" 2>/dev/null &
        probe=$!
        probe_start=$(stamp "$probe") || probe_start=
        polls=0
        while same "$probe" "$probe_start" && test "$(state "$probe")" != Z; do
            if test "$polls" -ge 10 || { test "$activation" = pending && ! display_has_time; }; then
                same "$probe" "$probe_start" && kill -KILL "$probe" 2>/dev/null || :
                return 2
            fi
            polls=$((polls+1))
            sleep 0.1
        done
        # A failed stat or an uninterruptible child must not delay return.
        if test -d "/proc/$probe" && test "$(state "$probe")" != Z; then return 2; fi
        wait "$probe" || return 1
        # Parse one complete record. An unexpected mode may still be
        # scanning, so distinguish it from an absent mode or buffer.
        binding=$(awk '
            /^connectors=/ { next }
            { sub(/^input=Some\("fts_ts"\) /, ""); records++ }
            /^mode=(None|Some\(\([0-9]+, [0-9]+\)\)) framebuffer=(None|Some\(framebuffer::Handle\([1-9][0-9]*\)\))$/ {
                if (/=None/) result="inactive"
                else if (!/^mode=Some\(\(720, 720\)\)/) result="mismatch"
                else { sub(/^.*Handle\(/, ""); sub(/\)\)$/, ""); result=$0 }
            }
            END { if (records == 1) print result }
        ' "$probe_file") || return 2
        case "$binding" in
            inactive|mismatch) scanout=$binding;;
            ''|*[!0-9]*) scanout=unknown;;
            *) scanout=active; return_fb=$binding;;
        esac
    }
    sys_value() { cat "$1" 2>/dev/null || echo unknown; }
    display_deadline=0
    if display_uptime; then
        display_deadline=$((display_now+1200))
        # dev.sh stop polls for 36 seconds, including cleanup and port recovery.
        # Reserve three seconds for publishing exit-code and the final host poll.
        if test -f dev.stop && test ! -L dev.stop; then
            stop_mtime=$(stat -c %Y dev.stop 2>/dev/null) || stop_mtime=
            wall_now=$(date +%s) || wall_now=
            case "$stop_mtime:$wall_now" in
                :*|*:|*[!0-9:]*) display_deadline=0;;
                *)
                    stop_age=$((wall_now-stop_mtime))
                    stop_remaining=$((33-stop_age))
                    if test "$stop_age" -lt 0; then display_deadline=0
                    elif test "$stop_remaining" -lt 12; then
                        display_deadline=$((display_now+stop_remaining*100))
                    fi;;
            esac
        fi
    fi
    # A previous build may have only --inspect (which also opens event0).
    # Prefer the read-only DRM query that needs neither input nor fb0.
    option=--scanout
    probe_file=
    if test -x ./air-display && test ! -L ./air-display; then
        probe_file=$(mktemp ./return.XXXXXX) || probe_file=
    fi
    probes=0 activation=unavailable
    while :; do
        scanout=unknown return_fb=unknown
        if test -n "$probe_file"; then
            if probe_display "$option"; then :
            elif test "$?" = 1 && test "$option" = --scanout && return_app_running &&
                { test "$activation" != pending || display_has_time; }; then
                option=--inspect
                probe_display "$option" || :
            fi
        fi
        fb0=ready
        for pair in virtual_size:720,720 bits_per_pixel:32 pan:0,0 stride:2880 rotate:0 state:0; do
            value=$(sys_value "/sys/class/graphics/fb0/${pair%%:*}")
            case "$value" in
                "${pair#*:}") ;;
                unknown|'') fb0=unknown;;
                *) fb0=mismatch; break;;
            esac
        done
        brightness=$(sys_value /sys/class/backlight/rk28_bl/actual_brightness)
        bl_power=$(sys_value /sys/class/backlight/rk28_bl/bl_power)
        case "$brightness" in
            0) backlight=off;;
            [1-9]|[1-9][0-9]|[1-9][0-9][0-9]|1000) backlight=on;;
            *) backlight=unknown;;
        esac
        case "$bl_power" in 0|unknown) ;; 1|2|3|4) backlight=off;; *) backlight=unknown;; esac
        # The input descriptor may predate the first modeset.
        if test "$scanout" = unknown; then activation=unavailable; break; fi
        if test "$scanout" != inactive && test "$backlight" != off; then
            if test "$scanout" = mismatch; then activation=mismatch
            elif test "$activation" = pending; then activation=delayed
            else activation=immediate; fi
            break
        fi
        activation=pending
        display_uptime && test $((display_now+100)) -le "$display_deadline" || break
        sleep 1
        if ! return_app_running; then activation=interrupted; break; fi
        display_has_time || break
    done
    if test -n "$probe_file"; then rm -f "$probe_file" || :; fi
    battery=$(sys_value /sys/class/power_supply/battery/status)
    if test "$battery" = 'Not charging'; then battery=Not_charging; fi
    autosleep=$(sys_value /sys/power/autosleep)
    log "return_display scanout=$scanout fb=$return_fb fb0=$fb0 backlight=$backlight brightness=$brightness bl_power=$bl_power battery=$battery autosleep=$autosleep activation=$activation probes=$probes physical=unverified"
    return_app_running || exit 9
    pm_status=off
    if test -e pm25.failed || test -e pm25.dirty || test -L pm25.dirty; then pm_status=unknown; fi
    log "restarted=$new watchdog=$wd after_ppm=$(cat /data/co2) pm25=$pm_status"
}

# An opt-in, single discharge window. Ordinary dev still requires external power.
battery_preflight() {
    test "$battery_trial" = true && test "$mode" = live && test "$trial" = dev &&
        test ! -e battery.ready && test ! -L battery.ready &&
        test ! -e shutdown.token && test ! -L shutdown.token &&
        test ! -e pm25.ready && test ! -L pm25.ready &&
        test ! -e pm25.dirty && test ! -L pm25.dirty &&
        test ! -e pm25.failed && test ! -L pm25.failed &&
        ./local-air --help | grep -q -- '--battery-check' &&
        ./local-air --battery-check
}
arm_battery() {
    test -f armed && test ! -L armed && battery_preflight || return 1
    printf '%s\n' 600 >battery.ready || return 1
    export LOCAL_AIR_BATTERY_TRIAL=1
}
# Independent guard on Linux uptime. Never request shutdown. Allow time for
# checkpoint and panel cleanup before the normal watchdog takes over.
battery_watch() {
    if test -n "$stop_deadline"; then
        test "$now" -lt "$stop_deadline"
        return
    fi
    reason=
    supply=/sys/class/power_supply/battery
    charge=$(cat "$supply/capacity") || charge=
    status_now=$(cat "$supply/status") || status_now=
    case "$charge" in
        ''|*[!0-9]*) reason=capacity;;
        *) if ! test "$charge" -gt 30 || ! test "$charge" -le 100; then reason=charge; fi;;
    esac
    if ! test "$(cat "$supply/present")" = 1 ||
        ! test "$(cat "$supply/health")" = Good ||
        ! test "$(cat /sys/power/autosleep)" = off; then reason=health; fi
    case "$status_now" in
        Charging|Full)
            if test -n "$battery_deadline" && test "$returned" = false; then
                returned=true
                log "battery_guard returned charge=$charge"
            fi;;
        Discharging)
            if test "$returned" = true; then
                reason=second_discharge
            elif test -z "$battery_deadline"; then
                battery_deadline=$((now+600))
                log "battery_guard started charge=$charge deadline=$battery_deadline"
            elif test "$now" -ge "$battery_deadline"; then
                reason=timeout
            fi;;
        *) reason=unknown_power;;
    esac
    if test -n "$reason"; then
        log "battery_guard stop=$reason"
        if test ! -e dev.stop; then
            (set -C; : >dev.stop) || return 1
        fi
        stop_deadline=$((now+12))
    fi
    return 0
}

# Capability for the worker and panel, not a request to energize the sensor.
# Only display.json with an explicit pm25_enabled=true opts in.
pm25_io_ok() {
    test -x /usr/bin/io && test ! -L /usr/bin/io &&
        test "$(sha256sum /usr/bin/io | awk '{print $1}')" = c1c63f3c0d1aa31b6d144b55222b7eb8fdccd9986e675e1c34e737c6068c8bdd
}
arm_pm25() {
    test "$trial" = dev && test "$mode" = live && test -f armed &&
        test ! -e pm25.dirty && test ! -L pm25.dirty &&
        ./local-air --help | grep -q -- '--pm25-cleanup' &&
        pm25_io_ok || return 1
    : >pm25.ready || return 1
    export LOCAL_AIR_PM25_GUARD=1
}

# Called under a fresh recovery.lock file description in both supervisors.
# Only a reaped worker, a zombie or a different process generation is safe.
worker_gone() {
    if test "$worker_reaped" = true || test ! -d "/proc/$worker"; then return 0; fi
    old_start=$(stamp "$worker") || return 1
    test -n "$old_start" && { test "$old_start" != "$worker_start" || test "$(state "$worker")" = Z; }
}
pm25_clean() {
    test ! -e pm25.dirty && test ! -L pm25.dirty
}
cleanup_pm25() {
    pm25_clean && return 0
    test "$trial" = dev && test "$mode" = live && test -f pm25.ready &&
        test ! -L pm25.ready && test ! -L pm25.dirty && test ! -e pm25.failed &&
        worker_gone && pm25_io_ok || return 1
    # BusyBox on CGS1 lacks timeout. Never let a stuck child inherit the
    # recovery or station locks, and never signal a recycled PID.
    ./local-air --pm25-cleanup "$wd" "$wd_start" "$app" "$app_start" 8>&- 9>&- &
    cleaner=$!
    cleaner_start=$(stamp "$cleaner") || cleaner_start=
    attempts=0
    while same "$cleaner" "$cleaner_start" && test "$(state "$cleaner")" != Z; do
        if test "$attempts" -ge 40; then
            same "$cleaner" "$cleaner_start" && kill -KILL "$cleaner" 2>/dev/null || :
            sleep 0.05
            break
        fi
        attempts=$((attempts+1))
        sleep 0.1
    done
    # Never enter an unbounded wait if a stat read failed or SIGKILL is
    # pending in uninterruptible I/O. Only zombies and exited children are safe.
    if test -d "/proc/$cleaner" && test "$(state "$cleaner")" != Z; then
        return 1
    fi
    wait "$cleaner" && pm25_clean
}
recover_pm25() {
    if ! cleanup_pm25; then
        : >pm25.failed || :
        log "PM2.5 cleanup failed, shutdown blocked"
        return 1
    fi
}
cleanup_for_shutdown() (
    exec 8>recovery.lock
    flock 8 && test ! -e timed_out && test ! -e restored && recover_pm25
)

# Each private deployment issues one capability. Only an explicit confirmation
# in the UI publishes a complete copy of the UUID + LF as shutdown.request.
shutdown_id=
arm_shutdown() {
    rm -f shutdown.token shutdown.request
    shutdown_id=$(cat /proc/sys/kernel/random/uuid) || return 1
    echo "$shutdown_id" | grep -Eq '^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$' || return 1
    printf '%s\n' "$shutdown_id" >shutdown.token
}
valid_ticket() {
    test -n "$shutdown_id" && test -f "$1" && test ! -L "$1" &&
        test "$(wc -c <"$1")" -eq 37 && IFS= read -r ticket <"$1" &&
        test "$ticket" = "$shutdown_id"
}
claim_shutdown() {
    test "$trial" = dev && test ! -e dev.stop && test ! -e panel.reload &&
        valid_ticket shutdown.request && valid_ticket shutdown.token || return 1
    # Never overwrite the host's normal (empty) dev.stop. This link requests
    # the worker's existing orderly exit with SQLite checkpoint + heat state.
    ln shutdown.request dev.stop || return 1
    rm -f shutdown.token || :
    log "confirmed shutdown, waiting for checkpoint"
}
shutdown_after_checkpoint() {
    test "$trial" = dev && test "$mode" = live && test "$status" = 0 &&
        test "$panel_status" = 0 && valid_ticket dev.stop && valid_ticket shutdown.request || return 1
    rm shutdown.request || return 1
    cleanup_for_shutdown || return 1
    # --device-history performs PRAGMA integrity_check on the closed archive.
    ./local-air --device-history >/dev/null || return 1
    /bin/sync || return 1
    power=$(cat /sys/class/power_supply/battery/status) || return 1
    same "$wd" "$wd_start" && test "$(state "$wd")" = T &&
        same "$app" "$app_start" && test "$(state "$app")" = Z &&
        test ! -e restored && test ! -e timed_out && valid_ticket dev.stop &&
        pm25_clean && test ! -e pm25.failed || return 1
    # CGS1 enters charge mode on external power. Use init for orderly
    # unmounting on battery. Never force shutdown or retry a failed request.
    case "$power" in
        Charging|Full) log "shutdown mode=charge"; /sbin/reboot charge;;
        Discharging) log "shutdown mode=poweroff"; /sbin/poweroff;;
        *) return 1;;
    esac
}

case "$mode" in
    verify) app=$2; wd=$3; wd_start=$4; verify_return; log "PASS verify"; exit 0;;
    timeout|stall|panel-stall|dev-stall|dev-stop|failure|live) ;;
    *) exit 2;;
esac
mkdir once
if test "$mode" = live; then
    # Serialize across separate copies. Only the station writes its own archive.
    exec 9</data/bin/watchdog.sh
    flock -n 9
    test "$(sha256sum /data/bin/watchdog.sh | awk '{print $1}')" = 07b61bb67ff58a97e0f92de5b8bf0a94ca106e27ba3afa50f322817b8896dad7
    test "$(sha256sum /data/bin/SnowApp | awk '{print $1}')" = 11a35e073b2fb13d459743d0f57c51d21dabcea45d47e2111430dac215fe9598
    test "$(readlink -f /var/lock)" = /tmp
    grep -qx 'co2_type=2' /data/etc/setting.ini
    grep -qx 'pm25_enabled=false' /data/etc/setting.ini
    grep -Eq '^(Full|Charging)$' /sys/class/power_supply/battery/status
    test "$(cat /sys/power/autosleep)" = off
    test -x ./local-air
    ./local-air --help | grep -q -- '--probe-co2'
    wd=$(pidof watchdog.sh)
    app=$(pidof SnowApp)
    single "$wd"
    single "$app"
    test "$(tr '\000' ' ' < /proc/"$wd"/cmdline)" = '/bin/sh /data/bin/watchdog.sh '
    test "$(readlink /proc/"$app"/exe)" = /data/bin/SnowApp
    test "$(awk '{print $4}' /proc/"$app"/stat)" = "$wd"
    test "$(awk '{print $4}' /proc/"$wd"/stat)" = 1
    # Avoid the vendor launcher's short-interval restart counter. Linux USER_HZ=100.
    awk 'NR==1 {now=$1; next} {exit !(now - $22/100 > 120)}' /proc/uptime /proc/"$app"/stat
    test "$(head -1 /tmp/LCK..ttyS0)" = "$app"
    owns "$app" /dev/ttyS0
    for status in /proc/"$app"/task/*/status; do
        grep -Eq '^TracerPid:[[:space:]]+0$' "$status"
    done
    db_inode=$(ls -i /data/etc/Snow.db | awk '{print $1}')
    single "$db_inode"
    if test "$trial" = panel || test "$trial" = dev; then
        test -x ./air-display
        ./air-display --inspect
        test "$(cat /sys/class/backlight/rk28_bl/actual_brightness)" -gt 0
        owns "$app" /dev/input/event0
        awk '$2 ~ /:4963$/ && $4=="0A" {exit 1}' /proc/net/tcp
    fi
    if test "$trial" = station || test "$trial" = dev; then
        if test "$trial" = station; then
            cmp -s ./local-air @CGS_ROOT@/local-air
        else
            test ! -e dev.stop
            pm25_clean
            test ! -e pm25.ready && test ! -L pm25.ready || exit 2
            : >recovery.lock
            if "$battery_trial"; then battery_preflight; else arm_shutdown; fi
        fi
        ./local-air --help | grep -q -- "--$trial-handoff"
        ./local-air --device-history
        df -k /data | awk 'NR==2 {ok=($4>8192)} END{exit !ok}'
        log "station_seconds=$seconds"
    elif test "$seconds" -gt 0; then
        ./local-air --help | grep -q -- '--record-handoff'
        grep -qx 'prepare_duration=720' /data/etc/setting.ini
        awk 'NR==1 {now=$1; next} {exit !(now - $22/100 > 750)}' /proc/uptime /proc/"$app"/stat
        for attr in 3-0044/temper_humidy 3-0058/iaq_measure; do
            test -r "/sys/devices/2005e000.i2c/i2c-3/$attr"
        done
        awk -F= -v now="$(date +%s)" '$1=="POWEROFF_TIME" {age=now-$2; good=age>=0 && age<590} END{exit !good}' /data/etc/temp_fix.ini
        df -k /tmp | awk 'NR==2 {ok=($4>8192)} END{exit !ok}'
        test ! -e samples.sqlite3
        if test "$trial" = stream; then
            # Require the loopback-only USB relay. Do not use another local broker.
            relay=$(pidof mqtt-usb)
            single "$relay"
            port_inode=$(awk '$2=="0100007F:49C3" && $4=="0A" {print $10}' /proc/net/tcp)
            single "$port_inode"
            owns "$relay" "socket:[$port_inode]"
            awk '$2 ~ /:4963$/ && $4=="0A" {exit 1}' /proc/net/tcp
        fi
        log "record_seconds=$seconds"
    fi
    app_start=$(stamp "$app")
    log "original=$app watchdog=$wd before_ppm=$(cat /data/co2)"
else
    sleep 45 &
    wd=$!
fi
wd_start=$(stamp "$wd")
test -n "$wd_start"
test "$(state "$wd")" = S

# The worker keeps its PID through exec. It cannot suspend anything until
# another process has independently armed recovery.
worker_reaped=false
(
    n=0
    until test -f armed; do
        n=$((n+1)); test "$n" -lt 40 || exit 3; sleep 0.05
    done
    same "$wd" "$wd_start" || exit 3
    kill -STOP "$wd"
    n=0
    until test "$(state "$wd")" = T; do
        n=$((n+1)); test "$n" -lt 20 || exit 4; sleep 0.05
    done
    log "paused=$wd"
    case "$mode" in
        timeout|stall) exec sleep 30;;
        panel-stall) while :; do log "mock commit"; sleep 1; done;;
        dev-stall|dev-stop)
            n=0
            while ! test -e dev.stop; do
                n=$((n+1))
                echo "cycle=$n" >worker.health
                sleep 1
            done
            exit 0;;
        failure) exit 42;;
    esac
    same "$app" "$app_start" || exit 5
    test "$(pidof SnowApp)" = "$app"
    test "$(state "$wd")" = T
    test ! -e /data/etc/Snow.db-journal
    kill -TERM "$app"
    sleep 3
    if test "$(state "$app")" != Z; then
        # Same fallback as dashboard/install/activate.sh, with an extra
        # quiescence check. If busy, resume this app instead of killing it.
        same "$app" "$app_start" || exit 5
        test "$(pidof SnowApp)" = "$app"
        test "$(readlink /proc/"$app"/exe)" = /data/bin/SnowApp
        test "$(state "$wd")" = T
        kill -STOP "$app"
        sleep 0.1
        test "$(state "$app")" = T
        test ! -e /data/etc/Snow.db-journal
        test ! -e /data/etc/Snow.db-wal
        awk -v pid="$app" -v ino="$db_inode" '$5 == pid && $6 ~ (":" ino "$") {exit 1}' /proc/locks
        log "term_ignored=$app database_idle"
        kill -KILL "$app"
    fi
    n=0
    until test "$(state "$app")" = Z; do
        n=$((n+1)); test "$n" -lt 20 || exit 6; sleep 0.05
    done
    log "exited=$app"
    if test "$trial" = station; then
        exec @CGS_ROOT@/local-air --station-handoff "$wd" "$wd_start" "$app" "$app_start" --duration "$seconds"
    elif test "$trial" = dev; then
        if "$battery_trial"; then
            arm_battery || exit 2
        else
            arm_pm25 || log "PM2.5 unavailable, continuing with four sensors"
        fi
        exec ./local-air --dev-handoff "$wd" "$wd_start" "$app" "$app_start"
    elif test "$trial" = panel; then
        exec ./local-air --record-handoff "$wd" "$wd_start" "$app" "$app_start" --duration "$seconds" --port 18787
    elif test "$trial" = stream; then
        exec ./local-air --record-handoff "$wd" "$wd_start" "$app" "$app_start" --duration "$seconds" --port 18787 --mqtt-port 18883 --mqtt-id lab --ha-discovery
    elif test "$seconds" -gt 0; then
        exec ./local-air --record-handoff "$wd" "$wd_start" "$app" "$app_start" --duration "$seconds"
    fi
    exec ./local-air --probe-co2-handoff "$wd" "$wd_start" "$app" "$app_start"
) &
worker=$!
worker_start=$(stamp "$worker")
test -n "$worker_start"

panel=false
case "$trial" in
    panel|panel-stall|dev|dev-stall|dev-stop)
        panel=true
        if test "$trial" = panel || test "$trial" = dev; then
            flag=--panel
            if test "$trial" = dev; then flag=--dev-panel; fi
            ./air-display "$flag" "$wd" "$wd_start" "$app" "$app_start" "$worker" "$worker_start" >panel.log 2>&1 &
        elif test "$trial" = dev-stop; then
            (sleep 2; : >dev.stop; while ! test -e panel.stop; do sleep 0.1; done) &
        else
            sleep 30 >panel.log 2>&1 &
            seconds=30
        fi
        ui=$!
        ui_start=$(stamp "$ui")
        test -n "$ui_start";;
esac

stop_panel() {
    if "$panel"; then
        : >panel.stop || :
        attempts=0
        panel_limit=8
        while test "$attempts" -lt "$panel_limit"; do
            same "$ui" "$ui_start" && test "$(state "$ui")" != Z || break
            if test -e wifi.active; then panel_limit=100; fi
            attempts=$((attempts+1))
            sleep 0.05
        done
        if same "$ui" "$ui_start" && test "$(state "$ui")" != Z; then
            kill -KILL "$ui" 2>/dev/null || :
        fi
    fi
}
resume() (
    if test "$trial" = dev; then
        exec 8>recovery.lock
        flock 8
        if test -e restored || test -e timed_out; then return 0; fi
    fi
    if test "$trial" = dev; then rm -f shutdown.token shutdown.request || :; fi
    stop_panel
    if test "$trial" = dev; then recover_pm25 || :; fi
    if test "$mode" = live && same "$app" "$app_start" && test "$(state "$app")" = T; then
        kill -CONT "$app" || :
    fi
    same "$wd" "$wd_start" || return 1
    kill -CONT "$wd"
    log "resumed=$wd via=$1"
    if test "$1" = timer; then : >timed_out; else : >restored; fi
)
monitor_dev() {
    # Each heartbeat is replaced only after a new measurement / displayed sample.
    # Watch the first field (cycle or sample), never touches or diagnostic output.
    read -r up rest </proc/uptime || return 0
    last=${up%.*}
    last_panel=$last
    worker_cycle=
    panel_cycle=
    battery_deadline= stop_deadline= returned=false
    while sleep 1; do
        test ! -e restored || break
        read -r up rest </proc/uptime || break
        now=${up%.*}
        if ! same "$worker" "$worker_start" || test "$(state "$worker")" = Z; then
            # Give the waiting parent first chance to finish a normal stop.
            # Allow for panel Wi-Fi restoration and bounded PM cleanup.
            n=0
            while test ! -e restored && test "$n" -lt 11; do
                sleep 1 || break
                n=$((n+1))
            done
            break
        fi
        if ! same "$ui" "$ui_start" || test "$(state "$ui")" = Z; then
            log "panel exited"; break
        fi
        if test -s worker.health && read -r token rest <worker.health && test "$token" != "$worker_cycle"; then
            worker_cycle=$token
            last=$now
        fi
        if test -s panel.health && read -r token rest <panel.health && test "$token" != "$panel_cycle"; then
            panel_cycle=$token
            last_panel=$now
        fi
        if test $((now-last)) -ge 12; then log "worker stalled"; break; fi
        if test $((now-last_panel)) -ge 14; then log "panel stalled"; break; fi
        if "$battery_trial"; then
            battery_watch || break
        elif test -n "$worker_cycle" && test -n "$panel_cycle" && claim_shutdown; then
            # Keep independent recovery armed even if the worker or the
            # parent's integrity check stalls during the shutdown sequence.
            n=0
            while test ! -e restored && test "$n" -lt 20; do
                sleep 1 || break
                n=$((n+1))
            done
            break
        fi
    done
}
(
    trap '' HUP INT TERM
    : >armed
    if test "$trial" = dev || test "$trial" = dev-stall || test "$trial" = dev-stop; then
        monitor_dev
    elif test "$seconds" -eq 0 && test "$mode" != stall; then
        sleep 9 || :
    else
        # A committed cycle adds a line to the private log. Check elapsed
        # uptime too, so even an endlessly growing log has a hard deadline.
        read -r now rest </proc/uptime
        limit=$((${now%.*} + seconds + 12))
        last=${now%.*}
        bytes=0
        panel_samples=0
        last_panel=$last
        while ! test -e restored; do
            sleep 1 || break
            test ! -e restored || break
            read -r now rest </proc/uptime || break
            now=${now%.*}
            test "$now" -lt "$limit" || break
            size=$(wc -c <trial.log) || break
            if test "$size" -gt "$bytes"; then
                last=$now
                bytes=$size
            fi
            test $((now-last)) -lt 10 || break
            if "$panel"; then
                if ! same "$ui" "$ui_start" || test "$(state "$ui")" = Z; then
                    log "panel exited"; break
                fi
                panel_size=$(grep -c "^sample=" panel.log || :)
                test -n "$panel_size" || break
                if test "$panel_size" -gt "$panel_samples"; then
                    last_panel=$now
                    panel_samples=$panel_size
                fi
                if test $((now-last_panel)) -ge 12; then
                    log "panel stalled"; break
                fi
            fi
        done
    fi
    if ! test -e restored; then
        log "deadline"
        if same "$worker" "$worker_start"; then
            kill -KILL "$worker" 2>/dev/null || :
            while same "$worker" "$worker_start" && test "$(state "$worker")" != Z; do sleep 0.05; done
        fi
        resume timer
    fi
) &
timer=$!
status=0
wait "$worker" || status=$?
worker_reaped=true
panel_status=0
if test "$trial" = dev && test "$status" = 0 && valid_ticket dev.stop; then
    stop_panel
    wait "$ui" || panel_status=$?
    panel=false
    if shutdown_after_checkpoint; then
        # BusyBox may return after signalling init. If still running later,
        # recover SnowApp just as for a failed or cancelled shutdown.
        sleep 10 || :
    fi
    log "shutdown did not complete, restoring supervision"
fi
# If the timer intervened, let it be the sole path restoring supervision.
if test "$status" != 137; then
    resume exit
fi
log "worker_status=$status"
wait "$timer"
if "$panel"; then
    wait "$ui" || panel_status=$?
    log "panel_status=$panel_status"
fi
same "$wd" "$wd_start"
test "$(state "$wd")" != T
if test "$mode" != live; then
    kill -TERM "$wd"
    wait "$wd" || :
    case "$mode" in
        panel-stall|dev-stall) test "$status" = 137 && test -f timed_out && grep -q 'panel stalled' trial.log || exit 7;;
        dev-stop) test "$status" = 0 && test "$panel_status" = 0 && test -f restored || exit 8;;
        timeout|stall) test "$status" = 137 && test -f timed_out || exit 7;;
        failure) test "$status" = 42 && test -f restored || exit 8;;
    esac
else
    if same "$app" "$app_start" && test "$(state "$app")" != Z; then
        log "original_still_running=$app"
        exit 10
    fi
    verify_return
    pm25_clean && test ! -e pm25.failed || exit 11
    test "$status" = 0
    test "$panel_status" = 0
fi
log "PASS $trial"
