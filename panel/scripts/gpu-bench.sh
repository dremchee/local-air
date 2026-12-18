#!/bin/sh
# The vendor EGL library requires glibc. Keep this target separate from our musl panel.
set -eu
umask 077
cd "$(dirname "$0")/.."
case "$#:${1:-}" in
    0:|1:--device|1:--load-build|1:--verify|1:--lcd-build|1:--panel-build|1:--installer-build) ;;
    *) echo 'Usage: sh scripts/gpu-bench.sh [--device|--load-build|--verify|--lcd-build|--panel-build|--installer-build]' >&2; exit 2 ;;
esac
if [ -z "${ZIG:-}" ] && command -v zig >/dev/null 2>&1; then
    ZIG=$(command -v zig)
fi
export ZIG="${ZIG:-$PWD/../station/target/cross-tools/ziglang/zig}"
test -x "$ZIG" || { echo 'Set ZIG to the Zig executable.' >&2; exit 1; }
tools="$PWD/target/gpu-cross"
mkdir -p "$tools"
printf '%s\n' '#!/bin/sh' 'exec "$ZIG" cc -target arm-linux-gnueabihf.2.23 -mcpu=cortex_a7 "$@"' > "$tools/cc"
printf '%s\n' '#!/bin/sh' 'exec "$ZIG" ar "$@"' > "$tools/ar"
chmod 700 "$tools/cc" "$tools/ar"
export CRATE_CC_NO_DEFAULTS=1
# Zig otherwise builds bundled SQLite without size optimization. Keep these
# flags on C compilation only, separate from the final glibc linker invocation.
export CFLAGS_armv7_unknown_linux_gnueabihf="-Os -fPIC -ffunction-sections -fdata-sections"
export CC_armv7_unknown_linux_gnueabihf="$tools/cc"
export AR_armv7_unknown_linux_gnueabihf="$tools/ar"
export CARGO_TARGET_ARMV7_UNKNOWN_LINUX_GNUEABIHF_LINKER="$tools/cc"
target=armv7-unknown-linux-gnueabihf
if test "${1:-}" = --installer-build; then
    exec cargo build --locked --target "$target" --target-dir target/portable --release \
        --features gpu,device-assets --bin air-display
fi
if test "${1:-}" = --panel-build; then
    exec cargo build --offline --locked --target "$target" --target-dir target --release \
        --features gpu,device-assets --bin air-display
fi
if test "${1:-}" = --lcd-build; then
    exec cargo build --offline --locked --target "$target" --target-dir target --profile lcd \
        --features gpu-lcd --bin air-display
fi
features=device-assets,gpu-bench
run_preview=./ui-preview
case "${1:-}" in
    --verify|--load-build) features=device-assets,gpu,gpu-bench ;;
esac
if test "${1:-}" = --verify; then
    # Each process holds a CPU and a Mali UI alongside the installed panel.
    # Release both atlases and the compositor before testing the charts.
    run_preview='./ui-preview --verify-pages && ./ui-preview --verify-charts'
fi
cargo build --offline --locked --target "$target" --target-dir target --release \
    --features "$features" --example gpu_bench
case "${1:-}" in
    --device|--verify) ;;
    *) exit 0 ;;
esac

. ../tools/adb.sh
dir=$(remote 'test -c /dev/mali && test -c /dev/dri/card0 && test -r /usr/lib/libMali.so && umask 077 && mktemp -d /tmp/air-ui.XXXXXX')
session_dir ui "$dir"
cleanup() {
    remote "test ! -L $dir && cd $dir && { test ! -f ui-preview || rm ui-preview; } && cd / && rmdir $dir" >&2
}
trap cleanup EXIT
cp "target/$target/release/examples/gpu_bench" "$tools/ui-preview"
adb_files push "$dir" "$tools/ui-preview"
log="$tools/results.log"
remote_log "$log" "cd $dir && chmod 700 ui-preview && $run_preview && echo GPU_BENCH_OK" GPU_BENCH_OK ||
    { test ! -f "$log" || cat "$log" >&2; exit 1; }
cat "$log"
