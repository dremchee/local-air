#!/bin/sh
# Run from station. Copy a bounded ARM recording back to a new private directory.
set -eu
seconds=${1:-60}
case "$seconds" in ''|*[!0-9]*) echo 'expected seconds' >&2; exit 2;; esac
test "$seconds" -ge 5 && test "$seconds" -le 300 || exit 2
umask 077
bin=target/armv7-unknown-linux-musleabihf/release/local-air
test -f "$bin"
out=$(mktemp -d target/cgs1-live.XXXXXX)
echo "$out"
dir=$(adb -d shell 'test -f /data/bin/SnowApp && test -x /usr/bin/strace && umask 077 && mktemp -d /tmp/air-live.XXXXXX' | tr -d '\r\n')
echo "$dir" | grep -Eq '^/tmp/air-live\.[a-zA-Z0-9]{6}$'
echo "$dir" > "$out/device-path"
adb -d push "$bin" "$dir/"
adb -d shell "cd $dir && umask 077 && ulimit -c 0 && chmod 700 local-air && ./local-air --observe --duration $seconds --db samples.sqlite3 && echo AIR_LIVE_OK" | tr -d '\r' > "$out/events.log"
tail -5 "$out/events.log"
if adb -d shell "test -f $dir/samples.sqlite3 && echo HAVE_DB" | grep -q HAVE_DB; then
    adb -d pull "$dir/samples.sqlite3" "$out/samples.sqlite3"
    test "$(sqlite3 -readonly "$out/samples.sqlite3" 'PRAGMA quick_check')" = ok
    adb -d shell "cd $dir && rm samples.sqlite3"
fi
adb -d shell "cd $dir && rm local-air && rmdir $dir && echo AIR_LIVE_CLEAN" | grep AIR_LIVE_CLEAN
grep -qx AIR_LIVE_OK "$out/events.log"
sqlite3 -readonly "$out/samples.sqlite3" 'SELECT sensor,count(*),sum(ready),min(value),max(value) FROM observations GROUP BY sensor;'
