#!/bin/sh
# Run from station. Copy a bounded ARM recording back to a new private directory.
set -eu
. "$(dirname "$0")/../../../tools/adb.sh"
seconds=${1:-60}
case "$seconds" in ''|*[!0-9]*) echo 'expected seconds' >&2; exit 2;; esac
test "$seconds" -ge 5 && test "$seconds" -le 300 || exit 2
umask 077
bin=../target/armv7-unknown-linux-musleabihf/release/air-service
test -f "$bin"
mkdir -p target
out=$(mktemp -d target/cgs1-live.XXXXXX)
echo "$out"
dir=$(remote 'test -f /data/bin/SnowApp && test -x /usr/bin/strace && umask 077 && mktemp -d /tmp/air-live.XXXXXX')
session_dir live "$dir"
echo "$dir" > "$out/device-path"
cleanup() {
    # Keep any capture on the device until the local copy passes every check.
    remote "test ! -L $dir && cd $dir && rm -f air-service && rmdir $dir" >/dev/null 2>&1 || :
    echo "Check $dir on the device. Local files: $out" >&2
}
trap cleanup EXIT
adb_files push "$dir" "$bin"
remote_log "$out/events.log" "cd $dir && umask 077 && ulimit -c 0 && chmod 700 air-service && ./air-service --observe --duration $seconds --db samples.sqlite3 && echo AIR_LIVE_OK" AIR_LIVE_OK
tail -5 "$out/events.log"
adb -d pull "$dir/samples.sqlite3" "$out/samples.sqlite3"
adb_files verify "$dir" "$out/samples.sqlite3"
integrity=$(sqlite3 -readonly "$out/samples.sqlite3" 'PRAGMA quick_check')
test "$integrity" = ok
sqlite3 -readonly "$out/samples.sqlite3" 'SELECT sensor,count(*),sum(ready),min(value),max(value) FROM observations GROUP BY sensor;'
remote_ok "test ! -L $dir && cd $dir && rm air-service samples.sqlite3 && rmdir $dir" AIR_LIVE_CLEAN
trap - EXIT
