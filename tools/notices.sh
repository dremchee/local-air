#!/bin/sh
# Dependency inventory and license notices for the two ARM images, or for the
# simulator of this computer.
#
#   sh tools/notices.sh OUT_DIR [simulator]
set -eu
cd "$(dirname "$0")/.."
export LC_ALL=C
out=$1
mkdir -p tools/target
tmp=$(mktemp -d tools/target/notices.XXXXXX)
trap 'rm -rf "$tmp"' EXIT
# Cargo records local path suffixes in {p}. Keep only crate name/version and
# the declared license. This is a dependency inventory, not a license grant.
panel_target=armv7-unknown-linux-gnueabihf
panel_features=device-assets,compact-firmware
tree() {
    cargo tree --locked --edges normal --prefix none --format '{p}|{l}' "$@"
}
host=$(rustc -vV | sed -n 's/^host: //p')
{
    if [ "${2:-}" = simulator ]; then
        tree --manifest-path panel/tools/desktop/Cargo.toml --target "$host"
    else
        tree --manifest-path station/Cargo.toml --target armv7-unknown-linux-musleabihf --features compact-firmware
        tree --manifest-path panel/Cargo.toml --target "$panel_target" --features "$panel_features"
        tree --manifest-path tools/appliance/Cargo.toml
    fi
} >"$tmp/dependencies"
awk -F'|' '
    $1 ~ / \(\// {next}
    {split($1, p, " "); sub(/ \(\*\)$/, "", $2); print p[1] "\t" p[2] "\t" $2}
' "$tmp/dependencies" >"$tmp/external"
{
    printf 'crate\tversion\tdeclared_license\n'
    sort -u "$tmp/external"
} >"$out/RUST-DEPENDENCIES.tsv"
metadata() {
    cargo metadata --format-version 1 --locked "$@"
}
if [ "${2:-}" = simulator ]; then
    metadata --manifest-path panel/tools/desktop/Cargo.toml --filter-platform "$host" >"$tmp/simulator.json"
else
    arm=armv7-unknown-linux-musleabihf
    metadata --manifest-path panel/Cargo.toml --filter-platform "$panel_target" --features "$panel_features" >"$tmp/panel.json"
    metadata --manifest-path station/Cargo.toml --filter-platform "$arm" >"$tmp/station.json"
    metadata --manifest-path tools/appliance/Cargo.toml --filter-platform "$host" >"$tmp/host.json"
fi
cargo run --quiet --locked --manifest-path tools/appliance/Cargo.toml --example notices -- \
    "$out/RUST-DEPENDENCIES.tsv" "$tmp"/*.json \
    >"$out/THIRD-PARTY-NOTICES.txt"
