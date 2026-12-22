#!/bin/sh
set -eu
umask 077
cd "$(dirname "$0")/.."
case "$#:${1:-}" in
    0:|1:--device|1:--load-build|1:--verify|1:--rows|1:--shader|1:--lcd-build) ;;
    *) echo 'Usage: sh scripts/gpu-bench.sh [--device|--load-build|--verify|--rows|--shader|--lcd-build]' >&2; exit 2 ;;
esac
target=armv7-unknown-linux-gnueabihf
tools="$PWD/target/gpu-cross"
if test "${1:-}" = --lcd-build; then
    exec sh scripts/arm-cargo.sh build --offline --locked --profile lcd \
        --features gpu-lcd --bin air-display
fi
run_preview=./ui-preview
if test "${1:-}" = --verify; then
    # Each process holds a CPU and a Mali UI alongside the installed panel.
    # Release both atlases and the compositor before testing the charts.
    run_preview='./ui-preview --verify-pages && ./ui-preview --verify-charts'
fi
if test "${1:-}" = --rows; then
    run_preview='./ui-preview --rows'
fi
if test "${1:-}" = --shader; then
    run_preview='./ui-preview --shader'
fi
sh scripts/arm-cargo.sh build --offline --locked --release \
    --features device-assets,gpu-bench --example gpu_bench
case "${1:-}" in
    --device|--verify|--rows|--shader) ;;
    *) exit 0 ;;
esac

. ../tools/adb.sh
dir=$(remote 'test -c /dev/mali && test -c /dev/dri/card0 && test -r /usr/lib/libMali.so && umask 077 && mktemp -d /tmp/air-ui.XXXXXX')
session_dir ui "$dir"
cleanup() {
    remote "test ! -L $dir && cd $dir && { test ! -f ui-preview || rm ui-preview; } && cd / && rmdir $dir" >&2
}
trap cleanup EXIT
cp "../target/$target/release/examples/gpu_bench" "$tools/ui-preview"
adb_files push "$dir" "$tools/ui-preview"
log="$tools/results.log"
remote_log "$log" "cd $dir && chmod 700 ui-preview && $run_preview && echo GPU_BENCH_OK" GPU_BENCH_OK ||
    { test ! -f "$log" || cat "$log" >&2; exit 1; }
cat "$log"
