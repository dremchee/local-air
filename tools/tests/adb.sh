#!/bin/sh
# Exercise the host scripts without adb, hardware or ARM binaries.
set -eu
umask 077
root=$(CDPATH= cd -- "$(dirname "$0")/../.." && pwd)
. "$root/tools/adb.sh"
fixture=$(mktemp -d "${TMPDIR:-/tmp}/air-usb.XXXXXX")
trap 'rm -rf "$fixture"' EXIT
export fixture
mkdir "$fixture/bin" "$fixture/device"
export PATH="$fixture/bin:$PATH"
cd "$fixture"
cat > bin/adb <<'ADB'
#!/bin/sh
set -eu
test "$1" = -d
echo "$2" >> "$fixture/calls"
case "$2" in
    push)
        shift 2
        while test "$#" -gt 1; do
            cp "$1" "$fixture/device/"
            shift
        done
        test "$1" = /tmp/air-live.Abc123/ ;;
    pull)
        test "$3" = /tmp/air-live.Abc123/samples.sqlite3
        cp "$fixture/device/samples.sqlite3" "$4"
        if test "$fault" = pull; then printf x >> "$4"; fi ;;
    shell)
        cd "$fixture/device"
        case "$3" in
            *mktemp*) printf '/tmp/air-live.Abc123\r\n' ;;
            *sha256sum*)
                # Run just the generated checks in the fixture, emulating old adbd.
                checks=${3#*cd /tmp/air-live.Abc123 && }
                test "$checks" != "$3"
                sh -c "$checks" || : ;;
            *--observe*)
                test -f air-service
                sqlite3 samples.sqlite3 'CREATE TABLE observations(sensor,ready,value)'
                if test "$fault" = sqlite; then echo broken > samples.sqlite3; fi
                printf 'AIR_LIVE_OK\r\n'
                if test "$fault" = disconnect; then exit 1; fi ;;
            *'rm air-service samples.sqlite3'*) rm air-service samples.sqlite3; echo AIR_LIVE_CLEAN ;;
            *'rm -f air-service'*) rm -f air-service ;;
            *CGS1_INSPECT_COMPLETE*) echo CGS1_INSPECT_COMPLETE; exit 1 ;;
            *) exit 2 ;;
        esac ;;
    *) exit 2 ;;
esac
ADB
chmod 700 bin/adb
printf '%s\n' '#!/bin/sh' 'exec shasum -a 256 "$@"' >bin/sha256sum
chmod 700 bin/sha256sum

reject() {
    if "$@" >stdout 2>stderr; then
        echo "Unexpected success: $*" >&2
        exit 1
    fi
}

dir=/tmp/air-live.Abc123
session_dir live "$dir"
reject session_dir ui "$dir"
reject session_dir live "$dir/.."
reject session_dir live '/tmp/air-live.Abc12;'
reject session_dir live '/tmp/air-live.Abc.12'
reject session_dir live "/tmp/air-live.Abc
123"
reject session_dir live "$dir
$dir"

echo binary > ui-preview
echo '{}' > state.json
reject adb_files push "$dir" ui-preview missing
reject adb_files push "$dir" ui-preview 24h.json
reject adb_files push "$dir" invalid
shasum() { echo 'invalid'; }
reject adb_files push "$dir" ui-preview
shasum() { command shasum "$@"; return 1; }
reject adb_files push "$dir" ui-preview
unset -f shasum
test ! -e calls
adb_files push "$dir" ui-preview state.json
test "$(cat calls)" = "$(printf 'push\nshell')"
echo changed > state.json
reject adb_files verify "$dir" ui-preview state.json
rm device/state.json
ln -s ../state.json device/state.json
reject adb_files verify "$dir" state.json

scripts="$root/station/scripts/device"
reject sh "$scripts/inspect-device.sh"
mkdir station
cd station
bin=../target/armv7-unknown-linux-musleabihf/release
mkdir -p "$bin"
echo binary > "$bin/air-service"
export fault
for fault in disconnect pull sqlite; do
    reject sh "$scripts/observe-device.sh" 5
    test -f ../device/samples.sqlite3
    test ! -f ../device/air-service
    rm ../device/samples.sqlite3
done
fault=none
sh "$scripts/observe-device.sh" 5 >stdout
grep -qx AIR_LIVE_CLEAN stdout
test ! -f ../device/samples.sqlite3
test ! -f ../device/air-service
echo 'USB staging, transport failures and recording retention passed.'
