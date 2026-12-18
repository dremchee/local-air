#!/bin/sh
# Export from an unversioned checkout. Never traverse backups or build outputs.
set -eu
cd "$(dirname "$0")/.."
export COPYFILE_DISABLE=1
export LC_ALL=C
mkdir -p tools/target
tmp=$(mktemp -d tools/target/source.XXXXXX)
trap 'rm -rf "$tmp"' EXIT
out=$tmp/local-air
mkdir "$out"
# Only project sources from explicitly selected directories. Reject links
# even for an explicitly named file or a parent of a source directory.
set -- panel/src panel/examples station/src station/tests station/examples \
    crates/air-offsets/src crates/device-assets/src crates/device-paths/src \
    crates/device-paths/tests crates/forecast-model/src crates/mqtt-profile/src \
    crates/mqtt-profile/tests tools/appliance/src tools/telemetry/src tools/telemetry/tests \
    tools/diagnostics/src tools/diagnostics/tests tools/display/src tools/forecast/src
find "$@" \( -name '.*' -o -name target -o -name backups -o -name recordings -o -name private -o -name node_modules \) -prune -o -type f -name '*.rs' -print >"$tmp/list"
(cd panel && npm run --silent build) >&2
find panel/web \( -name '.*' -o -name node_modules \) -prune -o -type f \( -name '*.ts' -o -name '*.vue' -o -name '*.html' -o -name '*.css' \) -print >>"$tmp/list"
printf '%s\n' INSTALL.md HARDWARE.md docs/OTA.md rust-toolchain.toml device.toml \
    station/.cargo/config.toml panel/.cargo/config.toml panel/build.rs \
    panel/assets/local-air.svg panel/assets/navigation.svg panel/assets/web.svg \
    panel/assets/temperature.svg panel/assets/humidity.svg \
    station/scripts/arm-cargo.sh panel/scripts/arm-cargo.sh panel/scripts/gpu-bench.sh \
    station/scripts/appliance/appliance-guard.sh station/scripts/appliance/appliance-wifi.sh \
    station/scripts/appliance/appliance-ota-common.sh station/scripts/appliance/appliance-ota.sh.in \
    station/scripts/appliance/appliance-ota-watch.sh.in \
    station/scripts/appliance/appliance-start.sh.in station/scripts/appliance/appliance-upgrade.sh.in \
    station/tests/qml/tst_simulation.qml \
    panel/package.json panel/package-lock.json panel/vite.config.ts panel/tsconfig.json \
    panel/.oxfmtrc.json panel/.oxlintrc.json \
    panel/dist/index.html panel/dist/app.js panel/dist/style.css \
    crates/device-paths/build.rs crates/device-paths/layout.rs crates/device-assets/src/assets.txt \
    tools/appliance/build.rs tools/appliance/pins.txt tools/display/src/compare.html tools/display/src/resets.html \
    tools/forecast/src/zones.txt tools/diagnostics/src/mqtt/probe.yaml >>"$tmp/list"
for dir in panel station crates/air-offsets crates/device-assets crates/device-paths \
    crates/forecast-model crates/mqtt-profile tools; do
    printf '%s\n' "$dir/Cargo.toml" "$dir/Cargo.lock" >>"$tmp/list"
done
for dir in appliance diagnostics display forecast telemetry; do
    echo "tools/$dir/Cargo.toml" >>"$tmp/list"
done
sort -u "$tmp/list" >"$tmp/files"
while IFS= read -r f; do
    case "$f" in *[!a-zA-Z0-9./_-]*|*/../*|*/private/*|*/target/*|*/recordings/*|*/backups/*|*/node_modules/*) echo "Unexpected path: $f" >&2; exit 1;; esac
    test -f "$f"
    p=$f
    while :; do
        if test -L "$p"; then echo "Refusing symlink: $p" >&2; exit 1; fi
        case "$p" in */*) p=${p%/*};; *) break;; esac
    done
done <"$tmp/files"
# Strip local account names, file ownership and macOS metadata (quarantine,
# provenance, ACLs) from archive headers.
case "$(tar --version)" in
    *bsdtar*) set -- --uid 0 --gid 0 --uname root --gname root --no-xattrs --no-acls --no-mac-metadata;;
    *GNU*) set -- --owner=0 --group=0 --numeric-owner --no-xattrs --no-acls;;
    *) echo "Expected bsdtar or GNU tar" >&2; exit 1;;
esac
tar "$@" -cf "$tmp/files.tar" -T "$tmp/files"
tar -xf "$tmp/files.tar" -C "$out"
test -f tools/installer.mk && test ! -L tools/installer.mk || exit 1
# Exported installers use the supplied production assets, even without Node.js.
printf 'export CGS_WEB_PREBUILT ?= 1\n' >"$out/Makefile"
cat tools/installer.mk >>"$out/Makefile"
# Cargo records local path suffixes in {p}. Keep only crate name/version and
# the declared license. This is a dependency inventory, not a license grant.
panel_target=armv7-unknown-linux-musleabihf
panel_features=device-assets
if test "${GPU:-0}" = 1; then
    panel_target=armv7-unknown-linux-gnueabihf
    panel_features=gpu,device-assets
fi
tree() {
    cargo tree --locked --edges normal --prefix none --format '{p}|{l}' "$@"
}
{
    tree --manifest-path station/Cargo.toml --target armv7-unknown-linux-musleabihf
    tree --manifest-path panel/Cargo.toml --target "$panel_target" --features "$panel_features"
    tree --manifest-path tools/appliance/Cargo.toml
} >"$tmp/dependencies"
awk -F'|' '
    $1 ~ / \(\// {next}
    {split($1, p, " "); sub(/ \(\*\)$/, "", $2); print p[1] "\t" p[2] "\t" $2}
' "$tmp/dependencies" >"$tmp/external"
{
    printf 'crate\tversion\tdeclared_license\n'
    sort -u "$tmp/external"
} >"$out/RUST-DEPENDENCIES.tsv"
for name in vue vue-router; do
    cmp "panel/node_modules/$name/LICENSE" "tools/notices/$name/LICENSE" ||
        { echo "Review $name notices" >&2; exit 1; }
done
metadata() {
    cargo metadata --format-version 1 --locked "$@"
}
arm=armv7-unknown-linux-musleabihf
metadata --manifest-path panel/Cargo.toml --filter-platform "$panel_target" --features "$panel_features" >"$tmp/panel.json"
metadata --manifest-path station/Cargo.toml --filter-platform "$arm" >"$tmp/station.json"
metadata --manifest-path tools/appliance/Cargo.toml --filter-platform "$(rustc -vV | sed -n 's/^host: //p')" >"$tmp/host.json"
cargo run --quiet --locked --manifest-path tools/appliance/Cargo.toml --example notices -- \
    "$out/RUST-DEPENDENCIES.tsv" "$tmp/panel.json" "$tmp/station.json" "$tmp/host.json" \
    >"$out/THIRD-PARTY-NOTICES.txt"
# Readable modes independent of the local umask.
chmod -R u=rwX,go=rX "$out"
tar "$@" -czf "$tmp/source.tar.gz" -C "$tmp" local-air
mv "$tmp/source.tar.gz" tools/target/local-air-source.tar.gz
echo "tools/target/local-air-source.tar.gz"
