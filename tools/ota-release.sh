#!/bin/sh
# Sign the ARM pair from `make firmware` as the online release.
#
#   sh tools/ota-release.sh notes TAG             print release notes
#   sh tools/ota-release.sh sequence TAG          print the release number
#   sh tools/ota-release.sh pack TAG KEY OUT_DIR  write local-air-cgs1.lair
#                                                 and local-air-cgs1-usb.tar
#
# Only stable tags vMAJOR.MINOR.PATCH are releases. The number is
# MAJOR*1000000 + MINOR*1000 + PATCH, so it grows with every version.
# KEY is a base64 PKCS#8 Ed25519 key, normally the OTA_SIGNING_KEY secret.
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
pack)
    [ $# -eq 4 ] || exit 2
    tag=$2 key=$3 out=$4
    v=$(version "$tag") || { echo "not a stable release tag: $tag" >&2; exit 2; }
    n=$(sequence "$tag")
    [ -n "$key" ] || { echo "the signing key is empty" >&2; exit 2; }
    mkdir -p "$out"
    notes "$tag" >"$out/notes.md"
    secret=$(mktemp -d)
    trap 'rm -rf "$secret"' EXIT INT TERM
    chmod 700 "$secret"
    (umask 077 && printf '%s' "$key" | openssl base64 -d -A >"$secret/release.pk8")
    cargo run --quiet --locked --manifest-path panel/Cargo.toml --features device-assets --example ota -- \
        pack "$secret/release.pk8" "$n" "$v" "$(cat "$out/notes.md")" \
        station/target/portable/armv7-unknown-linux-musleabihf/release/air-service \
        panel/target/portable/armv7-unknown-linux-gnueabihf/release/air-display \
        "$out/local-air-cgs1.lair"
    (cd "$out" && shasum -a 256 local-air-cgs1.lair >local-air-cgs1.lair.sha256)
    # Files for the browser installer on Pages, with a plan signed by the same key.
    usb=$secret/usb
    mkdir "$usb"
    cp station/target/portable/armv7-unknown-linux-musleabihf/release/air-service \
        panel/target/portable/armv7-unknown-linux-gnueabihf/release/air-display "$usb/"
    cargo run --quiet --locked --manifest-path panel/Cargo.toml --features device-assets --example ota -- \
        public "$secret/release.pk8" "$secret/release.pub"
    cargo run --quiet --locked --manifest-path tools/Cargo.toml --bin web-usb -- "$usb" "$secret/release.pub"
    cargo run --quiet --locked --manifest-path panel/Cargo.toml --features device-assets --example ota -- \
        sign "$secret/release.pk8" "$usb/plan.json" "$usb/plan.sig"
    sh tools/notices.sh "$usb"
    cp LICENSE "$usb/LICENSE"
    cp "$(rustc --print sysroot)/share/doc/rust/COPYRIGHT-library.html" "$usb/COPYRIGHT-library.html.txt"
    tar -cf "$out/local-air-cgs1-usb.tar" -C "$usb" .
    echo "signed $v as release $n"
    ;;
*)
    sed -n '2,10p' "$0" >&2
    exit 2
    ;;
esac
