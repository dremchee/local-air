#!/bin/sh
# Run from station. Stop the test server before removing its database.
set -eu
umask 077
runner=${QMLTESTRUNNER:-qmltestrunner}
cargo build --offline --locked --bin air-service
stage=$(mktemp -d "${TMPDIR:-/tmp}/air-qml.XXXXXX")
pid=
cleanup() {
    if test -n "$pid"; then
        kill "$pid" 2>/dev/null || :
        wait "$pid" 2>/dev/null || :
    fi
    rm -f "$stage/url" "$stage/Endpoint.js" "$stage/tst_simulation.qml" \
        "$stage/history.sqlite3" "$stage/history.sqlite3-wal" \
        "$stage/history.sqlite3-shm" "$stage/history.sqlite3-journal"
    rmdir "$stage"
}
trap cleanup EXIT
trap 'exit 130' INT TERM HUP
cp tests/qml/tst_simulation.qml "$stage/"
bin="${CARGO_TARGET_DIR:-../target}/debug/air-service"
# Seven quarters end at exactly 75 complete fault cycles.
"$bin" --simulate --db "$stage/history.sqlite3" --scenario faults --at-ms 6300000 > /dev/null
"$bin" --simulate --db "$stage/history.sqlite3" \
    --port 0 --speed 5 --duration 6 > "$stage/url" &
pid=$!
for attempt in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20; do
    test -s "$stage/url" && break
    sleep 0.1
done
IFS= read -r url <"$stage/url"
port=${url#http://127.0.0.1:}
port=${port%/v1/state}
case "$port" in ''|0*|*[!0-9]*) exit 1 ;; esac
test "$port" -le 65535
test "$url" = "http://127.0.0.1:$port/v1/state"
printf 'var url = "%s"\n' "$url" > "$stage/Endpoint.js"
QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software "$runner" -input "$stage"
status=0
wait "$pid" || status=$?
pid=
exit "$status"
