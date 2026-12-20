#!/bin/sh
# Exercise early failures without launching Qt, Docker or the real replay.
set -eu
umask 077
root=$(CDPATH= cd -- "$(dirname "$0")/../.." && pwd)
fixture=$(mktemp -d "${TMPDIR:-/tmp}/air-processes.XXXXXX")
trap 'rm -rf "$fixture"' EXIT
cd "$fixture"
mkdir bin scripts tests tests/qml target target/debug tmp
export PATH="$PWD/bin:$PATH" TMPDIR="$PWD/tmp" CARGO_TARGET_DIR="$PWD/target"
: >tests/qml/tst_simulation.qml
: >frames
printf '%s\n' '#!/bin/sh' 'exit 0' >bin/cargo
printf '%s\n' '#!/bin/sh' 'touch runner-started' 'exit 1' >bin/runner
export QMLTESTRUNNER="$PWD/bin/runner"
cat >target/debug/air-service <<'SERVER'
#!/bin/sh
case "$*" in *--port*) ;; *) exit 0 ;; esac
echo $$ > child
touch "$3-wal" "$3-shm" "$3-journal"
echo "http://127.0.0.1:$port/v1/state"
exec sleep 8
SERVER
cat >replay <<'REPLAY'
#!/bin/sh
echo $$ > child
echo invalid
exec sleep 8
REPLAY
chmod 700 bin/* target/debug/air-service replay

check_cleanup() {
    if sh "$1"; then exit 1; fi
    pid=$(cat child)
    if kill -0 "$pid" 2>/dev/null; then
        echo "Child still running after $1 failed" >&2
        kill "$pid" 2>/dev/null || :
        exit 1
    fi
    rm child
    test -z "$(ls -A tmp)"
}
qml="$root/station/scripts/checks/check-qml.sh"
export port=1234/path
check_cleanup "$qml"
test ! -e runner-started
port=1234
check_cleanup "$qml"
test -e runner-started
echo '10000 4000000' > output
check_cleanup "$root/station/scripts/recording/measure.sh"

# Even valid artifact metadata cannot turn a failed build into a runnable test.
cp "$root/station/scripts/stand-runners.sh" scripts/
printf '%s\n' '#!/bin/sh' 'echo "$1" >> docker-calls' >bin/docker
chmod 700 bin/docker
cat >scripts/arm-cargo.sh <<'BUILD'
echo '{"executable":"/bin/sh"}'
exit 1
BUILD
if sh scripts/stand-runners.sh; then exit 1; fi
test "$(cat docker-calls)" = version
test -z "$(find target -name 'stand-runners.*')"
echo 'QML and replay cleanup and failed ARM build checks passed.'
