#!/bin/sh
# Run from station. The test server exits on its own even if Qt fails.
set -eu
runner=${QMLTESTRUNNER:-qmltestrunner}
cargo build --offline --locked --bin local-air
stage=$(mktemp -d "${TMPDIR:-/tmp}/air-qml.XXXXXX")
cleanup() {
    for file in url history.sqlite3 Endpoint.js tst_simulation.qml; do
        if test -f "$stage/$file"; then rm "$stage/$file"; fi
    done
    rmdir "$stage"
}
trap cleanup EXIT
cp tests/qml/tst_simulation.qml "$stage/"
bin="${CARGO_TARGET_DIR:-target}/debug/local-air"
# Seven quarters end at exactly 75 complete fault cycles.
"$bin" --simulate --db "$stage/history.sqlite3" --scenario faults --at-ms 6300000 > /dev/null
"$bin" --simulate --db "$stage/history.sqlite3" \
    --port 0 --speed 5 --duration 6 > "$stage/url" &
pid=$!
for attempt in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20; do
    test -s "$stage/url" && break
    sleep 0.1
done
url=$(cat "$stage/url")
case "$url" in
    http://127.0.0.1:*/v1/state) printf 'var url = "%s"\n' "$url" > "$stage/Endpoint.js" ;;
    *) exit 1 ;;
esac
QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software "$runner" -input "$stage"
wait "$pid"
