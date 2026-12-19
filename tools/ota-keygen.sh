#!/bin/sh
# Create the release signing key once and hand it to GitHub Actions.
#
#   sh tools/ota-keygen.sh [DIR]
#
# Writes DIR/release.pk8 (private, keep an offline backup) and
# DIR/release.pub (32 bytes, goes to each CGS1 with ota-enable), then stores
# the private key as the OTA_SIGNING_KEY secret of the "release" environment.
# The key never passes through the terminal. Requires an authenticated gh.
set -eu
cd "$(dirname "$0")/.."
dir=${1:-$HOME/local-air-signing}
repo=${GITHUB_REPOSITORY:-dremchee/local-air}

if [ -e "$dir/release.pk8" ]; then
    echo "$dir/release.pk8 already exists. Devices trust its public key." >&2
    echo "Replacing it means running ota-enable over USB on every CGS1." >&2
    exit 1
fi
gh auth status >/dev/null
mkdir -p "$dir"
chmod 700 "$dir"
cargo run --quiet --locked --manifest-path panel/Cargo.toml --features device-assets --example ota -- \
    keygen "$dir/release.pk8" "$dir/release.pub"

gh api --method PUT "repos/$repo/environments/release" >/dev/null
openssl base64 -A <"$dir/release.pk8" |
    gh secret set OTA_SIGNING_KEY --repo "$repo" --env release

echo "Public key: $dir/release.pub"
printf 'SHA-256 fingerprint: '
shasum -a 256 "$dir/release.pub" | cut -d' ' -f1
echo "Back up $dir/release.pk8 offline, for example in a password manager."
