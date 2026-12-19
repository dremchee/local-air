#!/bin/sh
# The CGS1 Mali driver uses the vendor glibc ABI.
set -eu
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
command_name="$1"
shift
exec cargo "$command_name" --target "$target" "$@"
