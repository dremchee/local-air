#!/bin/sh
# Render in tmpfs without opening the panel, touch input or UART.
set -eu
umask 077
. "$(dirname "$0")/../../tools/adb.sh"
bin=${ARM_DISPLAY:-../target/armv7-unknown-linux-gnueabihf/release/air-display}
state=${1:?provide an existing /v1/state JSON file}
battery=${2:-100}
link=${3:-offline}
case "$battery" in ''|*[!0-9]*) exit 2;; esac
test "$battery" -le 100
case "$link" in online|offline) ;; *) exit 2;; esac
mkdir -p target
out=$(mktemp -d target/verify.XXXXXX)
echo "$out"
cp "$state" "$out/state.json"
# Use a distinct process name so pidof air-display still finds only the LCD owner.
cp "$bin" "$out/ui-preview"
inputs="ui-preview state.json"
case "${4:-}" in
    --guide) ../target/release/air-display --guide-preview "$out/state.json" "$out/mac/guide";;
    --segments|--history)
        cp "$(dirname "$state")/24h.json" "$out/24h.json"
        cp "$(dirname "$state")/30d.json" "$out/30d.json"
        inputs="$inputs 24h.json 30d.json"
        ../target/release/air-display --history-preview "$out/state.json" "$out/24h.json" "$out/30d.json" "$out/mac/history";;
    ''|--profile) ;;
    *) exit 2;;
esac
if test "${4:-}" = --segments; then
    echo '{"simulated":true,"mqtt":null}' >"$out/health.json"
    inputs="$inputs health.json"
    ../target/release/air-display --mqtt-preview "$out/health.json" "$out/mac/mqtt"
    ../target/release/air-display --screen-preview "$out/state.json" "$out/mac/screen"
    ../target/release/air-display --system-preview "$out/state.json" "$out/mac/system"
fi
../target/release/air-display "$out/state.json" "$out/mac" "$battery" "$link"
dir=$(remote 'test -x /data/bin/SnowApp && umask 077 && mktemp -d /tmp/air-ui.XXXXXX')
session_dir ui "$dir"
cleanup() {
    remote_ok "test ! -L $dir && cd $dir || exit 1
        rm -f $inputs
        for d in frames screen system history mqtt guide; do
            test ! -L \$d || exit 1
            if test -d \$d; then rm -f \$d/*.png && rmdir \$d || exit 1; fi
        done
        rmdir $dir" CLEAN
}
trap cleanup EXIT
# Only the fixed filenames assembled above are split here.
(cd "$out" && adb_files push "$dir" $inputs)
remote_log "$out/device.log" "cd $dir && chmod 700 ui-preview && umask 077 && ulimit -c 0 && ./ui-preview state.json frames $battery $link && echo DONE" DONE
cat "$out/device.log"
mkdir "$out/arm"
for png in "$out"/mac/*.png; do
    adb -d pull "$dir/frames/${png##*/}" "$out/arm/" >/dev/null
done
if test "${4:-}" = --guide; then
    remote_log "$out/guide.log" "cd $dir && umask 077 && ulimit -c 0 &&
        ./ui-preview --guide-preview state.json guide && echo DONE" DONE
    cat "$out/guide.log"
    adb -d pull "$dir/guide" "$out/arm/" >/dev/null
fi
if test "${4:-}" = --segments || test "${4:-}" = --history; then
    remote_log "$out/history.log" "cd $dir && umask 077 && ulimit -c 0 &&
        ./ui-preview --history-preview state.json 24h.json 30d.json history && echo DONE" DONE
    adb -d pull "$dir/history" "$out/arm/" >/dev/null
fi
if test "${4:-}" = --segments; then
    remote_log "$out/segments.log" "cd $dir && umask 077 && ulimit -c 0 &&
        ./ui-preview --screen-preview state.json screen &&
        ./ui-preview --mqtt-preview health.json mqtt &&
        ./ui-preview --system-preview state.json system &&
        ./ui-preview --motion-profile state.json && echo DONE" DONE
    cat "$out/segments.log"
    for group in screen system mqtt; do
        adb -d pull "$dir/$group" "$out/arm/" >/dev/null
    done
fi
# Small font rounding differences can occur between ARM and Apple Silicon.
sh ../tools/run.sh compare-arm "$out" "${4:-}"
if test "${4:-}" = --profile; then
    remote_log "$out/profile.log" "cd $dir && ulimit -c 0 && for mode in cold warm warm cold; do
        ./ui-preview --profile state.json \$mode || exit 1
    done && echo COMPLETE" COMPLETE
    cat "$out/profile.log"
fi
