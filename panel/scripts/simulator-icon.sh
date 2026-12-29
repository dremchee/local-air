#!/bin/sh
# Use the same vector as both web interfaces. Leave a margin for the Dock.
set -eu
source_dir=$(dirname "$0")/../../site/content/public
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
icons="$work/LocalAir.iconset"
mkdir "$icons"
{
    echo '<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="-88 -88 896 896">'
    echo '<rect width="720" height="720" rx="162" fill="#0f0f0f" stroke="#555"/>'
    sed -n '/<g id="rotor"/,/<\/g>/{s/fill="#131516"/fill="white"/;p;}' "$source_dir/favicon.svg"
    echo '</svg>'
} >"$work/icon.svg"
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
