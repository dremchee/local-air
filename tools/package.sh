#!/bin/sh
# Bundle the installer with notices from its corresponding source export.
set -eu
cd "$(dirname "$0")/.."
export COPYFILE_DISABLE=1
export LC_ALL=C
test "$(uname -sm)" = "Darwin arm64" || { echo "Expected macOS arm64" >&2; exit 1; }
binary=${1:-tools/target/release/local-air}
test -x "$binary" && test ! -L "$binary" || { echo "Expected an installer executable" >&2; exit 1; }
file -b "$binary" | grep -q 'Mach-O 64-bit executable arm64'
# Only an installer built with both device images can install.
"$binary" info >/dev/null || { echo "Build the installer with make installer" >&2; exit 1; }
# Notices and documents must come from the current checkout, not an older export.
sh tools/source.sh >/dev/null
tmp=$(mktemp -d tools/target/package.XXXXXX)
trap 'rm -rf "$tmp"' EXIT
out=$tmp/files
mkdir "$out"
cp "$binary" "$out/local-air"
for f in INSTALL.md HARDWARE.md docs/OTA.md RUST-DEPENDENCIES.tsv THIRD-PARTY-NOTICES.txt; do
    mkdir -p "$(dirname "$out/$f")"
    tar -xOf tools/target/local-air-source.tar.gz "local-air/$f" >"$out/$f"
    test -s "$out/$f"
done
docs=$(rustc --print sysroot)/share/doc/rust
test -s "$docs/COPYRIGHT-library.html" || { echo 'Install rust-docs for this toolchain' >&2; exit 1; }
cp "$docs/COPYRIGHT-library.html" "$out/"
(
    cd "$out"
    shasum -a 256 ./local-air ./*.md ./docs/*.md ./*.tsv ./*.txt ./*.html >SHA256SUMS
    zip -Xqr ../package.zip ./*
    unzip -tq ../package.zip
    mkdir ../check
    unzip -q ../package.zip -d ../check
    cd ../check
    shasum -a 256 -c SHA256SUMS
)
mv "$tmp/package.zip" tools/target/local-air-macos-arm64.zip
echo "tools/target/local-air-macos-arm64.zip"
