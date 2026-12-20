#!/bin/sh
# A release candidate for the browser. No host installer or OEM files.
set -eu
cd "$(dirname "$0")/.."
sh tools/source.sh
out=$(mktemp -d tools/target/package.XXXXXX)
trap 'rm -rf "$out"' EXIT
cp station/target/portable/armv7-unknown-linux-musleabihf/release/air-service "$out/"
cp panel/target/portable/armv7-unknown-linux-gnueabihf/release/air-display "$out/"
cargo run --quiet --locked --manifest-path tools/Cargo.toml --bin web-usb -- "$out"
for name in RUST-DEPENDENCIES.tsv THIRD-PARTY-NOTICES.txt; do
    tar -xOf tools/target/local-air-source.tar.gz "local-air/$name" >"$out/$name"
    test -s "$out/$name"
done
cp LICENSE "$out/LICENSE"
cp "$(rustc --print sysroot)/share/doc/rust/COPYRIGHT-library.html" "$out/COPYRIGHT-library.html.txt"
(cd "$out" && shasum -a 256 ./* >SHA256SUMS && shasum -a 256 -c SHA256SUMS)
mkdir -p tools/target/cgs1
# Drop obsolete generated binaries before publishing the new checksums.
rm -f tools/target/cgs1/local-air
cp "$out"/* tools/target/cgs1/
