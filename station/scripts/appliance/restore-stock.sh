# Shared by first boot and Diagnostics on the touch panel. Run with sh -e.
# The supervisor owns the hand-off to SnowApp. Never run two UIs together.
base=@CGS_ROOT@
root=@CGS_BIN@
ctrl=/tmp/air-appliance
start=/data/etc/init.d/start.sh
regular() { test -f "$1" && test ! -L "$1"; }
absent() { test ! -e "$1" && test ! -L "$1"; }
hash() { sha256sum "$1" | awk '{print $1}'; }
for dir in "$base" "$root" "$ctrl"; do test -d "$dir"; test ! -L "$dir"; done
regular "$ctrl/session"
work=$(cat "$ctrl/session")
case "$work" in /tmp/air-station.??????) ;; *) exit 1;; esac
case "${work#/tmp/air-station.}" in *[!a-zA-Z0-9]*) exit 1;; esac
test -d "$work"
test ! -L "$work"
test "$work" -ef .
test -s "$ctrl/ready"
regular restore-stock.v1
regular "$root/launcher"
exec 8<"$root/launcher"
if command -v flock >/dev/null; then
    flock -n 8
fi
regular "$root/original"
regular "$start"
regular /data/bin/SnowApp
regular /data/bin/watchdog.sh
test "$(hash /data/bin/watchdog.sh)" = 07b61bb67ff58a97e0f92de5b8bf0a94ca106e27ba3afa50f322817b8896dad7
stock_hash=$(hash "$root/original")
case "$stock_hash/$(hash /data/bin/SnowApp)" in
    c38d532b44f02922aa850c247f0ddd227265c7873a35a20e9ac71ac21b9627e6/a39016531620a874668ee322f0e976f48e47943742c54c8a7291b9e830c91abb) ;;
    *) exit 1;;
esac
test ! -L "$base/ota"
for f in "$base/ota/install" "$base/ota/trial" "$base/ota/previous" "$ctrl/returned" "$ctrl/result" return.request shutdown.request usb.restart station.stop panel.stop; do absent "$f"; done
if test "${1:-}" = --end-trial; then absent "$root/keep"; fi
if regular "$root/keep"; then
    if regular "$base/ota/dispatcher" && test "$base/ota/dispatcher" -ef "$start"; then
        regular "$base/ota/original"
        cmp -s "$root/original" "$base/ota/original"
    else
        test "$root/launcher" -ef "$start"
    fi
else
    absent "$root/keep"
    cmp -s "$root/original" "$start"
fi
if test "${1:-}" = --uninstall; then private_install || exit 1; fi
sh -n "$root/original"
grep -Eq '^(Charging|Full)$' /sys/class/power_supply/battery/status
test "$(cat /sys/class/power_supply/battery/capacity)" -ge 50
if ! cmp -s "$root/original" "$start"; then
    tmp=$(mktemp /data/etc/init.d/.restore.XXXXXX)
    trap 'rm -f "$tmp"' 0
    cp "$root/original" "$tmp"
    chmod 700 "$tmp"
    cmp -s "$root/original" "$tmp"
    sync
    mv -f "$tmp" "$start"
    trap - 0
fi
cmp -s "$root/original" "$start"
rm -f "$root/keep" "$ctrl/ota"
sync
if test "${1:-}" = --uninstall; then
    ln restore-stock.v1 return.request
    uninstall_after_return
else
    # A plain stop request never authorizes clearing the local profile.
    (set -C; : >return.request)
fi
