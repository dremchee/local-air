#!/bin/sh
# Use the same vector as both web interfaces. Leave a margin for the Dock.
set -eu
source_dir=$(dirname "$0")/../../site/content/public
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
icons="$work/LocalAir.iconset"
mkdir "$icons"
sed -e '/<style>/,/<\/style>/d' \
    -e 's/viewBox="[^"]*"/viewBox="-214 -214 428 428"/' \
    -e 's/id="disc"/id="disc" stroke="#555" stroke-width="1"/' \
    "$source_dir/favicon.svg" >"$work/icon.svg"
for size in 16 32 128 256 512; do
    for scale in 1 2; do
        pixels=$((size * scale))
        suffix=
        if [ "$scale" = 2 ]; then suffix=@2x; fi
        sips -s format png -z "$pixels" "$pixels" "$work/icon.svg" \
            --out "$icons/icon_${size}x${size}$suffix.png" >/dev/null
    done
done
iconutil -c icns "$icons" -o "$1"
