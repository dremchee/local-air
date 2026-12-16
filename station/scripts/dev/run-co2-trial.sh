#!/bin/sh
# Run from station. Only explicit "live", "record", "panel", "stream" and "station" may stop the installed app.
set -eu
umask 077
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
bin=target/armv7-unknown-linux-musleabihf/release/local-air
test -x "$bin"
sh ../tools/run.sh paths check "$bin"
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
executables=local-air
if test "$mode" = panel; then
    display=../panel/target/armv7-unknown-linux-musleabihf/release/air-display
    test -x "$display"
    sh ../tools/run.sh paths check "$display"
    set -- "$@" "$display"
    executables="local-air air-display"
fi
dir=$(adb -d shell 'test -x /usr/bin/setsid && test -f /data/bin/SnowApp && umask 077 && mktemp -d /tmp/air-trial.XXXXXX' | tr -d '\r\n')
echo "$dir" | grep -Eq '^/tmp/air-trial\.[a-zA-Z0-9]{6}$'
echo "$dir" > "$out/device-path"
echo "$mode $out $dir"
adb -d push "$@" "$dir/"
for f in "$@"; do
    sha=$(shasum -a 256 "$f" | awk '{print $1}')
    adb -d shell "sha256sum $dir/${f##*/}" | grep -q "^$sha "
done
adb -d shell "cd $dir && chmod 700 $executables && umask 077 && { setsid sh -c 'sh co2-trial.sh $mode $seconds; echo \$? >exit-code' </dev/null >trial.log 2>&1 & sleep 0.3; test -f trial.log && echo DETACHED; }" | grep DETACHED
for n in $(seq 1 $((seconds+60))); do
    sleep 1
    if adb -d shell "test -s $dir/exit-code && echo FINISHED" | grep -q FINISHED; then
        adb -d shell "cd $dir && cat trial.log && echo status=\$(cat exit-code)" | tr -d '\r' > "$out/trial.log"
        tail -8 "$out/trial.log"
        if test "$mode" = panel; then
            adb -d pull "$dir/panel.log" "$out/panel.log"
            tail -4 "$out/panel.log"
            adb -d pull "$dir/first.png" "$out/first.png"
            if adb -d shell "test -s $dir/ready.png && echo READY" | grep -q READY; then
                adb -d pull "$dir/ready.png" "$out/ready.png"
            fi
            grep -q '^verified ' "$out/panel.log"
            grep -q '^end ' "$out/panel.log"
        fi
        if test "$mode" = record || test "$mode" = stream || test "$mode" = panel; then
            adb -d pull "$dir/samples.sqlite3" "$out/samples.sqlite3"
            sha=$(shasum -a 256 "$out/samples.sqlite3" | awk '{print $1}')
            adb -d shell "sha256sum $dir/samples.sqlite3" | grep -q "^$sha "
            test "$(sqlite3 -readonly "$out/samples.sqlite3" 'PRAGMA integrity_check')" = ok
            test "$(sqlite3 -readonly "$out/samples.sqlite3" "SELECT count(*) FROM capture WHERE source='direct' AND duration_s=$seconds AND finished_ms IS NOT NULL")" = 1
            sqlite3 -readonly "$out/samples.sqlite3" 'SELECT sensor,count(*),sum(ready),round(min(value),3),round(max(value),3) FROM observations GROUP BY sensor; SELECT count(*) AS faults FROM faults;'
            test "$(sqlite3 -readonly "$out/samples.sqlite3" 'SELECT count(DISTINCT sensor) FROM observations WHERE ready=1')" = 4
        fi
        if test "$mode" = station; then
            adb -d shell "$root/local-air --device-history" | tr -d '\r' > "$out/history.json"
            grep '"integrity":"ok"' "$out/history.json"
        fi
        grep -qx 'status=0' "$out/trial.log"
        grep -q " PASS $mode$" "$out/trial.log"
        if test "$mode" = record || test "$mode" = stream || test "$mode" = panel; then
            adb -d shell "cd $dir && rm samples.sqlite3 && echo COPIED" | grep COPIED
        fi
        adb -d shell "cd $dir && rm -f local-air air-display dev.stop worker.health panel.stop panel.log first.png ready.png co2-trial.sh armed restored timed_out trial.log exit-code && rmdir once && rmdir $dir && echo CLEAN" | grep CLEAN
        exit 0
    fi
done
echo "Inspect $dir/trial.log over USB" >&2
exit 1
