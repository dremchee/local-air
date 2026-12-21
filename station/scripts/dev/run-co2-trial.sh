#!/bin/sh
# Run from station. Only explicit "live", "record", "panel", "stream" and "station" may stop the installed app.
set -eu
umask 077
. "$(dirname "$0")/../../../tools/adb.sh"
mode=${1:-}
seconds=0
case "$mode" in
    timeout|stall|panel-stall|dev-stall|dev-stop|failure|live) ;;
    panel) seconds=120; test "${2:-120}" = 120 || exit 2;;
    record|station|stream)
        seconds=${2:-}
        case "$seconds" in ''|0*|*[!0-9]*) exit 2;; esac
        test "$seconds" -ge 60 && test "$seconds" -le 3600 || exit 2;;
    *) echo "expected timeout, stall, panel-stall, dev-stall, dev-stop, failure, live, panel or record/stream/station SECONDS" >&2; exit 2;;
esac
root=$(sh ../tools/run.sh paths ROOT)
bin=../target/armv7-unknown-linux-musleabihf/release/air-service
test -x "$bin"
sh ../tools/run.sh paths check "$bin"
mkdir -p target
if test "$mode" = record || test "$mode" = stream || test "$mode" = panel; then
    mkdir -p recordings
    out=$(mktemp -d "recordings/$(date +%Y%m%d-%H%M%S).XXXXXX")
else
    out=$(mktemp -d target/co2-trial.XXXXXX)
fi
trial_scripts=$(mktemp -d target/trial-scripts.XXXXXX)
trap 'rm -f "$trial_scripts/co2-trial.sh"; rmdir "$trial_scripts"' EXIT
sh ../tools/run.sh paths render scripts/dev/co2-trial.sh > "$trial_scripts/co2-trial.sh"
set -- "$bin" "$trial_scripts/co2-trial.sh"
executables=air-service
if test "$mode" = panel; then
    display=../target/armv7-unknown-linux-gnueabihf/release/air-display
    test -x "$display"
    sh ../tools/run.sh paths check "$display"
    set -- "$@" "$display"
    executables="air-service air-display"
fi
dir=$(remote 'test -x /usr/bin/setsid && test -f /data/bin/SnowApp && umask 077 && mktemp -d /tmp/air-trial.XXXXXX')
session_dir trial "$dir"
echo "$dir" > "$out/device-path"
echo "$mode $out $dir"
adb_files push "$dir" "$@"
remote_ok "cd $dir && chmod 700 $executables && umask 077 && { setsid sh -c 'sh co2-trial.sh $mode $seconds; echo \$? >exit-code' </dev/null >trial.log 2>&1 & sleep 0.3; test -f trial.log; }" DETACHED
for n in $(seq 1 $((seconds+60))); do
    sleep 1
    state=$(remote "if test -s $dir/exit-code; then echo FINISHED; else echo WAIT; fi")
    if test "$state" = FINISHED; then
        remote_log "$out/trial.log" "cd $dir && cat trial.log && status=\$(cat exit-code) && echo status=\$status"
        tail -8 "$out/trial.log"
        if test "$mode" = panel; then
            adb -d pull "$dir/panel.log" "$out/panel.log"
            tail -4 "$out/panel.log"
            adb -d pull "$dir/first.png" "$out/first.png"
            ready=$(remote "if test -s $dir/ready.png; then echo READY; fi")
            if test "$ready" = READY; then
                adb -d pull "$dir/ready.png" "$out/ready.png"
            fi
            grep -q '^verified ' "$out/panel.log"
            grep -q '^end ' "$out/panel.log"
        fi
        if test "$mode" = record || test "$mode" = stream || test "$mode" = panel; then
            adb -d pull "$dir/samples.sqlite3" "$out/samples.sqlite3"
            adb_files verify "$dir" "$out/samples.sqlite3"
            checks=$(sqlite3 -readonly -bail "$out/samples.sqlite3" "
                PRAGMA integrity_check;
                SELECT count(*) FROM capture WHERE source='direct' AND duration_s=$seconds AND finished_ms IS NOT NULL;
                SELECT count(DISTINCT sensor) FROM observations WHERE ready=1;")
            test "$checks" = "$(printf 'ok\n1\n4')"
            sqlite3 -readonly "$out/samples.sqlite3" 'SELECT sensor,count(*),sum(ready),round(min(value),3),round(max(value),3) FROM observations GROUP BY sensor; SELECT count(*) AS faults FROM faults;'
        fi
        if test "$mode" = station; then
            remote_log "$out/history.json" "$root/air-service --device-history"
            grep '"integrity":"ok"' "$out/history.json"
        fi
        test "$(tail -1 "$out/trial.log")" = status=0
        grep -q " PASS $mode$" "$out/trial.log"
        if test "$mode" = record || test "$mode" = stream || test "$mode" = panel; then
            remote_ok "test ! -L $dir && cd $dir && rm samples.sqlite3" COPIED
        fi
        remote_ok "test ! -L $dir && cd $dir && rm -f air-service air-display dev.stop worker.health panel.stop panel.log first.png ready.png co2-trial.sh armed restored timed_out trial.log exit-code && rmdir once && rmdir $dir" CLEAN
        exit 0
    fi
done
echo "Inspect $dir/trial.log over USB" >&2
exit 1
