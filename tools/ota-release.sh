#!/bin/sh
# Sign the ARM pair from `make firmware` as the online release.
#
#   sh tools/ota-release.sh notes TAG             print release notes
#   sh tools/ota-release.sh sequence TAG          print the release number
#   sh tools/ota-release.sh tools TOOLS_DIR       build the signer and notices
#   sh tools/ota-release.sh pack TAG TOOLS_DIR OUT_DIR
#                                                 write local-air-cgs1.lair
#                                                 and local-air-cgs1-usb.tar
#
# "pack" takes the key from OTA_SIGNING_KEY. It builds nothing, so the build
# scripts and macros of the dependencies never run next to the key.
#
# Only stable tags vMAJOR.MINOR.PATCH are releases. The number is
# MAJOR*1000000 + MINOR*1000 + PATCH, so it grows with every version.
# The key is a base64 PKCS#8 Ed25519 key.
set -eu
cd "$(dirname "$0")/.."

# Keep within the 2048-byte notes limit of the signed header.
NOTES_LIMIT=1900

version() {
    v=${1#v}
    case $v in
    *[!0-9.]* | *..* | .* | *. | "") return 1 ;;
    esac
    IFS=. read -r major minor patch extra <<EOF
$v
EOF
    [ -n "$major" ] && [ -n "$minor" ] && [ -n "$patch" ] && [ -z "${extra:-}" ] || return 1
    for part in "$major" "$minor" "$patch"; do
        [ ${#part} -le 3 ] || return 1
    done
    echo "$v"
}

sequence() {
    v=$(version "$1") || { echo "not a stable release tag: $1" >&2; exit 2; }
    IFS=. read -r major minor patch <<EOF
$v
EOF
    # expr reads "08" as eight, where shell arithmetic would expect octal.
    echo $(( $(expr "$major" + 0) * 1000000 + $(expr "$minor" + 0) * 1000 + $(expr "$patch" + 0) ))
}

notes() {
    tag=$1
    version "$tag" >/dev/null || { echo "not a stable release tag: $tag" >&2; exit 2; }
    # The previous stable tag reachable from this one, if any.
    previous=$(git tag --merged "$tag^" --sort=-v:refname 'v*' 2>/dev/null |
        while read -r t; do version "$t" >/dev/null && { echo "$t"; break; }; done || true)
    range=${previous:+$previous..}$tag
    git log --no-merges --invert-grep --grep='^Release v[0-9]' --format='- %s' "$range" |
        LC_ALL=C tr -d '\000-\011\013-\037\177' |
        LC_ALL=C awk -v limit="$NOTES_LIMIT" '
            { if (used + length($0) + 1 > limit) { cut = 1; exit } print; used += length($0) + 1 }
            END { if (cut) print "- …" }'
}

case ${1:-} in
notes)
    [ $# -eq 2 ] || exit 2
    notes "$2"
    ;;
sequence)
    [ $# -eq 2 ] || exit 2
    sequence "$2"
    ;;
tools)
    [ $# -eq 2 ] || exit 2
    [ -z "${OTA_SIGNING_KEY:-}" ] || { echo "build the tools without the signing key" >&2; exit 2; }
    mkdir -p "$2/usb"
    target=${CARGO_TARGET_DIR:-target}
    cargo build --quiet --locked --manifest-path panel/Cargo.toml --features device-assets --example ota
    cargo build --quiet --locked --manifest-path tools/appliance/Cargo.toml --bin web-usb
    cp "$target/debug/examples/ota" "$target/debug/web-usb" "$2/"
    # Files that go into the USB archive as they are.
    sh tools/notices.sh "$2/usb"
    cp LICENSE "$2/usb/LICENSE"
    cp "$(rustc --print sysroot)/share/doc/rust/COPYRIGHT-library.html" "$2/usb/COPYRIGHT-library.html.txt"
    ;;
pack)
    [ $# -eq 4 ] || exit 2
    tag=$2 tools=$3 out=$4 key=${OTA_SIGNING_KEY:-}
    unset OTA_SIGNING_KEY
    v=$(version "$tag") || { echo "not a stable release tag: $tag" >&2; exit 2; }
    n=$(sequence "$tag")
    [ -n "$key" ] || { echo "the signing key is empty" >&2; exit 2; }
    mkdir -p "$out"
    notes "$tag" >"$out/notes.md"
    secret=$(mktemp -d)
    trap 'rm -rf "$secret"' EXIT INT TERM
    chmod 700 "$secret"
    (umask 077 && printf '%s' "$key" | openssl base64 -d -A >"$secret/release.pk8")
    "$tools/ota" pack "$secret/release.pk8" "$n" "$v" "$(cat "$out/notes.md")" \
        target/armv7-unknown-linux-musleabihf/firmware/air-service \
        target/armv7-unknown-linux-gnueabihf/firmware/air-display \
        "$out/local-air-cgs1.lair"
    (cd "$out" && shasum -a 256 local-air-cgs1.lair >local-air-cgs1.lair.sha256)
    # Files for the browser installer on Pages, with a plan signed by the same key.
    usb=$secret/usb
    mkdir "$usb"
    cp target/armv7-unknown-linux-musleabihf/firmware/air-service \
        target/armv7-unknown-linux-gnueabihf/firmware/air-display "$usb/"
    "$tools/ota" public "$secret/release.pk8" "$secret/release.pub"
    "$tools/web-usb" "$usb" "$secret/release.pub"
    "$tools/ota" sign "$secret/release.pk8" "$usb/plan.json" "$usb/plan.sig"
    # The commands that update an installed monitor over USB.
    cp station/scripts/appliance/usb-update.sh "$usb/update.sh"
    "$tools/ota" sign "$secret/release.pk8" "$usb/update.sh" "$usb/update.sig"
    cp "$tools"/usb/* "$usb/"
    tar -cf "$out/local-air-cgs1-usb.tar" -C "$usb" .
    echo "signed $v as release $n"
    ;;
*)
    sed -n '2,9p' "$0" >&2
    exit 2
    ;;
esac
