#!/bin/sh
# Invoke from panel. The HTTPS implementation requires a C cross compiler.
set -eu
if [ -z "${ZIG:-}" ] && command -v zig >/dev/null 2>&1; then
    ZIG=$(command -v zig)
fi
export ZIG="${ZIG:-$PWD/../station/target/cross-tools/ziglang/zig}"
if ! test -x "$ZIG"; then
    echo 'Set ZIG to a Zig executable or add zig to PATH.' >&2
    exit 1
fi
tools="$PWD/target/web-cross"
mkdir -p "$tools"
export CRATE_CC_NO_DEFAULTS=1
printf '%s\n' '#!/bin/sh' 'exec "$ZIG" cc -target arm-linux-musleabihf -mcpu=cortex_a7 -Os -fPIC -ffunction-sections -fdata-sections "$@"' > "$tools/cc"
printf '%s\n' '#!/bin/sh' 'exec "$ZIG" ar "$@"' > "$tools/ar"
chmod 700 "$tools/cc" "$tools/ar"
export CC_armv7_unknown_linux_musleabihf="$tools/cc"
export AR_armv7_unknown_linux_musleabihf="$tools/ar"
command_name="$1"
shift
cargo "$command_name" --target armv7-unknown-linux-musleabihf "$@"
