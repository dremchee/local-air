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
set -- panel/src panel/examples panel/tools/desktop/src station/src station/tests station/examples \
    extensions/air-addon-ui/src crates/air-files/src crates/air-journal/src extensions/air-lua/src core/air-offsets/src extensions/air-package/src extensions/air-worker/src \
    core/air-sensors/src interface/air-ui/src services/air-wifi/src platform/device-assets/src platform/device-paths/src \
    crates/forecast-model/src services/mqtt-profile/src platform/device-paths/tests services/mqtt-profile/tests \
    sdk/src xtask/src tools/appliance/src tools/appliance/examples tools/telemetry/src tools/telemetry/tests \
    tools/diagnostics/src tools/diagnostics/tests tools/display/src tools/forecast/src
find "$@" \( -name '.*' -o -name target -o -name backups -o -name recordings -o -name private -o -name node_modules \) -prune -o -type f -name '*.rs' -print >"$tmp/list"
(cd panel && npm run --silent build) >&2
find panel/web \( -name '.*' -o -name node_modules \) -prune -o -type f \( -name '*.ts' -o -name '*.vue' -o -name '*.html' -o -name '*.css' \) -print >>"$tmp/list"
printf '%s\n' LICENSE crates/LICENSE-MIT crates/LICENSE-APACHE INSTALL.md HARDWARE.md docs/OTA.md rust-toolchain.toml device.toml \
    Cargo.toml Cargo.lock .cargo/config.toml panel/build.rs \
    panel/assets/local-air.svg panel/assets/navigation.svg panel/assets/web.svg panel/assets/addons.svg \
    panel/assets/quick-wifi.svg panel/assets/quick-wifi-alert.svg panel/assets/quick-settings.svg \
    panel/assets/quick-brightness.svg panel/assets/quick-brightness-auto.svg \
    panel/assets/back.svg panel/assets/battery-frame.svg \
    panel/assets/about.svg panel/assets/backlight_max.svg panel/assets/backlight_min.svg \
    panel/assets/battery.svg panel/assets/battery_charging.svg panel/assets/button_history.svg \
    panel/assets/calibration.svg panel/assets/checked.svg panel/assets/confirm.svg \
    panel/assets/datetime.svg panel/assets/delete.svg panel/assets/dropdown.svg \
    panel/assets/echomode_normal.svg panel/assets/echomode_passwd.svg panel/assets/enlarge_left.svg \
    panel/assets/enlarge_mid.svg panel/assets/enlarge_right.svg panel/assets/enter.svg \
    panel/assets/icon_area.svg panel/assets/key_delete.svg panel/assets/key_lower.svg \
    panel/assets/key_upper.svg panel/assets/language.svg panel/assets/loading.svg \
    panel/assets/loading_small.svg panel/assets/location.svg panel/assets/offset.svg \
    panel/assets/point.svg panel/assets/poweroff.svg panel/assets/private.svg \
    panel/assets/refresh.svg panel/assets/reset.svg panel/assets/screen.svg \
    panel/assets/sensor.svg panel/assets/signal_lock_1.svg panel/assets/signal_lock_2.svg \
    panel/assets/signal_lock_3.svg panel/assets/signal_lock_4.svg panel/assets/slider.svg \
    panel/assets/standard.svg panel/assets/state_connecting.svg panel/assets/state_unusable.svg \
    panel/assets/tvoc_about.svg panel/assets/unit.svg panel/assets/upgrade.svg \
    panel/assets/wifi_disconnected.svg panel/assets/wifi_signal1.svg panel/assets/wifi_signal2.svg \
    panel/assets/wifi_signal3.svg panel/assets/wifi_signal4.svg panel/assets/wifi_unusable.svg \
    panel/assets/temperature.svg panel/assets/humidity.svg \
    panel/assets/dialog-air.svg panel/assets/dialog-clock.svg panel/assets/dialog-power.svg \
    panel/assets/dialog-reset.svg panel/assets/dialog-sensor.svg panel/assets/dialog-warning.svg \
    panel/assets/dialog-wifi.svg panel/assets/dialog-install.svg panel/assets/dialog-success.svg \
    station/scripts/arm-cargo.sh panel/scripts/arm-cargo.sh \
    station/scripts/appliance/appliance-guard.sh station/scripts/appliance/appliance-wifi.sh \
    station/scripts/appliance/appliance-ota-common.sh station/scripts/appliance/appliance-ota.sh.in \
    station/scripts/appliance/appliance-ota-watch.sh.in station/scripts/appliance/restore-stock.sh \
    station/scripts/appliance/uninstall.sh \
    station/scripts/appliance/appliance-start.sh.in station/scripts/appliance/appliance-upgrade.sh.in \
    station/tests/qml/tst_simulation.qml \
    panel/package.json panel/package-lock.json panel/vite.config.ts panel/tsconfig.json \
    panel/.oxfmtrc.json panel/.oxlintrc.json \
    panel/dist/index.html panel/dist/app.js panel/dist/style.css \
    platform/device-paths/build.rs platform/device-paths/layout.rs platform/device-assets/src/assets.txt \
    tools/appliance/build.rs tools/appliance/pins.txt tools/display/src/compare.html tools/display/src/resets.html \
    tools/forecast/src/zones.txt tools/diagnostics/src/mqtt/probe.yaml >>"$tmp/list"
for dir in panel station panel/tools/desktop sdk xtask extensions/air-addon-ui crates/air-files crates/air-journal \
    extensions/air-lua core/air-offsets extensions/air-package extensions/air-worker core/air-sensors interface/air-ui services/air-wifi platform/device-assets \
    platform/device-paths crates/forecast-model services/mqtt-profile \
    tools/appliance tools/diagnostics tools/display tools/forecast tools/telemetry; do
    printf '%s\n' "${dir%/}/Cargo.toml" >>"$tmp/list"
done
# Public assets and SDK fixtures required by workspace members. The explicit roots
# contain shipped assets only, and the same path and symlink checks apply below.
find panel/assets/fonts panel/assets/savers sdk/templates/basic sdk/templates/lua sdk/examples/rooms \
    extensions/air-lua/src extensions/air-package/fixtures \
    \( -name '.*' -o -name target -o -name private \) -prune -o \
    -type f \( -name '*.svg' -o -name '*.ttf' -o -name '*.json' -o -name '*.txt' -o -name '*.lua' -o -name 'README.md' \) -print >>"$tmp/list"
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
for name in vue vue-router; do
    cmp "panel/node_modules/$name/LICENSE" "tools/notices/$name/LICENSE" ||
        { echo "Review $name notices" >&2; exit 1; }
done
sh tools/notices.sh "$out"
# Readable modes independent of the local umask.
chmod -R u=rwX,go=rX "$out"
tar "$@" -czf "$tmp/source.tar.gz" -C "$tmp" local-air
mv "$tmp/source.tar.gz" tools/target/local-air-source.tar.gz
echo "tools/target/local-air-source.tar.gz"
