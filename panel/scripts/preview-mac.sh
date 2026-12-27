#!/bin/sh
# The default is offline. Only --usb polls the CGS1 over ADB.
# --tour [SCENE] replays ../site/screens.toml and rewrites the site screens.
# --watch stays in this terminal: after every save it builds the panel again
# and restarts the simulator. A build error leaves the old window open.
# --package TAG writes tools/target/local-air-simulator-macos.zip with the app
# of a release. Its new add-ons take the library from that tag.
set -eu
cd "$(dirname "$0")/.."
test "$(uname -s)" = Darwin || { echo "macOS required" >&2; exit 1; }
target="$PWD/../target"
app="$target/Local Air Preview.app"
mkdir -p "$target"
case "$*" in
    "--check --usb")
        exec cargo test --manifest-path tools/desktop/Cargo.toml --release --locked --offline -- --ignored --exact tests::replay_usb ;;
    "--usb"|"--usb --month")
        ;;
    "--package v"[0-9]*)
        export LOCAL_AIR_TAG="$2" MACOSX_DEPLOYMENT_TARGET=11.0 ;;
    ""|"--check"|"--watch"|"--tour"|"--tour "*) ;;
    *) echo "usage: $0 [--check] [--usb [--month]] [--tour [SCENE]] [--watch] [--package TAG]" >&2; exit 2 ;;
esac
build=$(mktemp -d "$target/demo.XXXXXX")
trap 'rm -rf "$build"' EXIT
if [ "${1:-}" = --usb ]; then
    # Run inside a separate bundle so the live monitor has the same Dock icon.
    app="$build/Local Air Preview.app"
    cargo build --release --locked --offline -p local-air-preview
else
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
        cargo test --release --locked --offline -p local-air-preview
        # The other ignored tests need a device, the stand or a project.
        DEMO_DATA="$build" cargo test --release --locked --offline -p local-air-preview -- --ignored \
            controls::tests:: sidebar::tests:: tests::replay_navigation project::tests::
        exit 0
    fi
fi
version=1
if [ "${1:-}" = --package ]; then
    app="$build/Local Air Simulator.app"
    version=${2#v}
fi
name=$(basename "$app" .app)
resources="$app/Contents/Resources"
mkdir -p "$app/Contents/MacOS" "$resources/forecast"
sh scripts/simulator-icon.sh "$resources/LocalAir.icns"
if [ "${1:-}" != --usb ]; then
    cp "$build/forecast/ready.json" "$resources/forecast/"
    cp "$build/"*.json "$resources/"
fi
rm -rf "$resources/packages"
preview=$target/release/local-air-preview
if [ "${1:-}" = --watch ]; then
    # Four times faster to build after a change than the release profile.
    cargo build --locked --offline -p local-air-preview -p air-addon \
        --bin local-air-preview --example pulse
    preview=$target/debug/local-air-preview
    # The add-on until a folder is opened in the window. LOCAL_AIR_ADDON
    # opens a folder or a program of your own.
    export LOCAL_AIR_DEFAULT_ADDON="$target/debug/examples/pulse"
fi
cp "$preview" "$build/preview"
mv -f "$build/preview" "$app/Contents/MacOS/local-air-preview"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleIconFile</key><string>LocalAir.icns</string>
<key>CFBundleName</key><string>$name</string>
<key>CFBundleExecutable</key><string>local-air-preview</string>
<key>CFBundleIdentifier</key><string>local.air.local-air-preview</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>$version</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>LSMinimumSystemVersion</key><string>11.0</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
if [ "${1:-}" = --usb ]; then
    "$app/Contents/MacOS/local-air-preview" "$@"
    exit 0
fi
if [ "${1:-}" = --package ]; then
    cp ../LICENSE ../crates/LICENSE-APACHE "$resources/"
    sh ../tools/notices.sh "$resources" simulator
    cp "$(rustc --print sysroot)/share/doc/rust/COPYRIGHT-library.html" "$resources/"
    # Without a paid Apple certificate macOS asks before the first start.
    codesign --force --sign - "$app"
    codesign --verify --strict "$app"
    mkdir -p ../tools/target
    archive="$PWD/../tools/target/local-air-simulator-macos.zip"
    rm -f "$archive"
    ditto -c -k --keepParent "$app" "$archive"
    echo "tools/target/local-air-simulator-macos.zip"
    exit 0
fi
if [ "${1:-}" != --watch ]; then
    open -n "$app"
    exit 0
fi
sources="src assets tools/desktop/src tools/desktop/template tools/shaders ../interface ../core
    ../crates ../services ../platform ../station/src"
simulator=
trap 'kill $simulator 2>/dev/null || true; rm -rf "$build"' EXIT
trap 'exit 130' INT TERM
start() {
    "$app/Contents/MacOS/local-air-preview" &
    simulator=$!
}
start
# Later starts stay in the background.
export LOCAL_AIR_RESTARTED=1
touch "$build/built"
echo "The simulator is open. Save a source file to see the change, close the window to stop."
# Closing the window ends the loop.
while kill -0 "$simulator" 2>/dev/null; do
    sleep 0.5
    # shellcheck disable=SC2086
    changed=$(find $sources -name target -prune -o -type f -newer "$build/built" -print | head -n 1)
    [ -n "$changed" ] || continue
    # The time from before the build, so a save during it counts.
    touch "$build/built"
    echo "Changed: $changed"
    # A changed add-on restarts alone, the simulator sees its new file.
    cargo build --locked --offline -p local-air-preview -p air-addon \
        --bin local-air-preview --example pulse || continue
    cmp -s "$preview" "$app/Contents/MacOS/local-air-preview" && continue
    kill "$simulator" 2>/dev/null || break
    wait "$simulator" 2>/dev/null || true
    cp "$preview" "$build/preview"
    mv -f "$build/preview" "$app/Contents/MacOS/local-air-preview"
    start
done
