#!/bin/sh
# Compare the two real ARM outputs. A rejected CLI flag alone does not show
# whether the linker dropped the associated preview and trial code.
set -eu
cd "$(dirname "$0")/../.."
export LC_ALL=C
full=target/firmware-full
small=target
panel=armv7-unknown-linux-gnueabihf/firmware/air-display
service=armv7-unknown-linux-musleabihf/firmware/air-service

check_markers() {
    image=$1
    expected=$2
    shift 2
    for marker do
        if grep -aFq -e "$marker" "$image"; then
            found=yes
        else
            test "$?" -eq 1 || exit 1
            found=no
        fi
        if test "$found" != "$expected"; then
            echo "Unexpected marker result in $image for $marker (expected $expected)" >&2
            exit 1
        fi
    done
}

check_pair() {
    base=$1
    tools=$2
    check_markers "$base/$panel" yes --station-panel --scanout --recover-settings \
        --device-layout --archive-v1 panel.health LOCAL_AIR_PANEL_SHA256 /api/debug-log
    check_markers "$base/$panel" "$tools" --guide-preview --boot-preview --profile \
        --check-display --dev-panel --inspect panel.events panel.reload 'timing page='
    check_markers "$base/$service" yes --setup-station --appliance-pm25-off \
        --device-history --device-layout --archive-v1 --wifi-status
    check_markers "$base/$service" "$tools" --simulate --station-handoff \
        --dev-handoff --record-handoff --observe --probe-co2
}

case "$#" in
    0) ;;
    1) test "$1" = --release-only || exit 2 ;;
    *) exit 2 ;;
esac
check_pair "$small" no
if test "$#" -eq 1; then exit 0; fi
check_pair "$full" yes

# Ask the regular USB packager to validate the release pair in isolation.
tmp=$(mktemp -d "$small/check.XXXXXX")
trap 'rm -rf "$tmp"' EXIT
cp "$small/$panel" "$small/$service" "$tmp/"
cargo run --quiet --locked --offline -p cgs1-appliance --bin web-usb -- "$tmp"
test -s "$tmp/plan.json"

total=0
for image in "$panel" "$service"; do
    before=$(wc -c <"$full/$image")
    after=$(wc -c <"$small/$image")
    total=$((total + before - after))
    printf '%s %d -> %d bytes (%d saved)\n' "${image##*/}" "$before" "$after" "$((before - after))"
done
printf 'Total saved %d bytes\n' "$total"
