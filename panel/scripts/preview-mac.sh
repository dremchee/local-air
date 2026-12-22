#!/bin/sh
# The default is offline. Only --usb polls the CGS1 over ADB.
# --tour [SCENE] replays ../site/screens.toml and rewrites the site screens.
# --addon DIR runs the add-on emulator in this terminal: DIR is the only
# add-on, loaded again after every save, with its problems printed here.
# --sdk builds the add-on SDK in target/sdk: lair, the simulator and examples.
set -eu
addon=
if [ "${1:-}" = --addon ]; then
    addon=$(cd "${2:?usage: $0 --addon DIR}" && pwd)
fi
cd "$(dirname "$0")/.."
test "$(uname -s)" = Darwin || { echo "macOS required" >&2; exit 1; }
target="$PWD/../target"
sdk="$target/sdk"
name="Local Air Preview"
app="$target/$name.app"
mkdir -p "$target"
case "$*" in
    "--check --usb")
        exec cargo test --manifest-path tools/desktop/Cargo.toml --release --locked --offline -- --ignored --exact tests::replay_usb ;;
    "--usb"|"--usb --month")
        exec cargo run --manifest-path tools/desktop/Cargo.toml --release --locked --offline -- "$@" ;;
    ""|"--check"|"--sdk"|"--tour"|"--tour "*|"--addon "*) ;;
    *) echo "usage: $0 [--check] [--usb [--month]] [--tour [SCENE]] [--addon DIR] [--sdk]" >&2; exit 2 ;;
esac
build=$(mktemp -d "$target/demo.XXXXXX")
trap 'rm -rf "$build"' EXIT
cargo build --release --locked --offline -p air-service -p local-air-preview \
    --bin air-service --bin local-air-preview --example forecast
bin=../target/release
"$bin/examples/forecast" "$build/forecast"
"$bin/air-service" --simulate --db "$build/demo.db" --scenario day --at-ms 86400000 >"$build/state.json"
for window in 24h 30d; do
    "$bin/air-service" --simulate --db "$build/demo.db" --history "$window" >"$build/$window.json"
done
if [ "${1:-}" = --tour ]; then
    command -v ffmpeg >/dev/null || { echo "ffmpeg required" >&2; exit 1; }
    "$target/release/local-air-preview" --tour "$build" ../site/screens.toml ../site/content/public/screens ${2:+"$2"}
    exit 0
fi
if [ "${1:-}" = --check ]; then
    DEMO_DATA="$build" cargo test --manifest-path tools/desktop/Cargo.toml --release --locked --offline
    exit 0
fi
if [ "${1:-}" = --sdk ]; then
    cargo build --release --locked --offline -p lair
    # Start over, so files of an earlier build do not stay in the SDK.
    rm -rf "$sdk"
    mkdir -p "$sdk/bin"
    cp "$target/release/lair" "$sdk/bin/"
    cp -R ../sdk/examples "$sdk/examples"
    cp ../sdk/README.md ../LICENSE "$sdk/"
    name="Local Air Simulator"
    app="$sdk/$name.app"
fi
resources="$app/Contents/Resources"
mkdir -p "$app/Contents/MacOS" "$resources/forecast"
cp "$build/forecast/ready.json" "$resources/forecast/"
cp "$build/"*.json "$resources/"
rm -rf "$resources/packages"
cp -R ../sdk/examples "$resources/packages"
# Add-ons from the local sandbox, next to the examples. The SDK is for other
# people and leaves them out.
if [ "${1:-}" != --sdk ]; then
    for sandbox in ../packages/*/; do
        [ -d "$sandbox" ] && cp -R "$sandbox" "$resources/packages/"
    done
fi
cp "$target/release/local-air-preview" "$build/preview"
mv -f "$build/preview" "$app/Contents/MacOS/local-air-preview"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleName</key><string>$name</string>
<key>CFBundleExecutable</key><string>local-air-preview</string>
<key>CFBundleIdentifier</key><string>local.air.local-air-preview</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>1</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
if [ "${1:-}" = --sdk ]; then
    # An ad hoc signature over the whole app. It names no developer.
    codesign --force --sign - "$app"
    echo "SDK ready: $(cd "$sdk" && pwd)"
    exit 0
fi
if [ -n "$addon" ]; then
    exec "$app/Contents/MacOS/local-air-preview" --addon "$addon"
fi
open -n "$app"
