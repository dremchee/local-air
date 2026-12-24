# The browser verifies the signature before splitting these ADB commands.
cd /data/.local-air/appliance
test -f manifest
test ! -L manifest
sha256sum manifest | awk '{print $1}'
# --- check
cd /data/.local-air
old=@OLD@
new=@NEW@
seq=@SEQUENCE@
regular() { test -f "$1" && test ! -L "$1"; }
absent() { test ! -e "$1" && test ! -L "$1"; }
pin() { regular "$1" && test "$(sha256sum "$1" | awk '{print $1}')" = "$2"; }
test -d ota
test ! -L ota
test ! -L appliance
for f in keep original air-service air-display appliance-guard.sh launcher; do regular "appliance/$f"; done
for f in air-service air-display launcher; do test -x "appliance/$f"; done
pin appliance/manifest "$old"
(cd appliance && sha256sum -c manifest >/dev/null)
regular ota/active
test "$(wc -c <ota/active)" -eq 65
test "$(cat ota/active)" = "$old"
test /data/etc/init.d/start.sh -ef ota/dispatcher
pin ota/dispatcher @DISPATCHER@
pin ota/watch @WATCH@
pin ota/public.key @KEY@
regular ota/original
cmp -s ota/original appliance/original
regular /tmp/air-appliance/ota
regular /tmp/air-appliance/ready
absent /tmp/air-appliance/returned
for f in disabled starting previous install trial incoming trash; do absent "ota/$f"; done
if ! absent ota/result; then
    regular ota/result
    awk -v n="$seq" '/^(installed|rolled_back) [1-9][0-9]*$/ {ok=n+0 > $2+0} END {exit !(NR==1 && ok)}' ota/result
fi
if ! absent ota/ready; then
    test -d ota/ready
    test ! -L ota/ready
fi
grep -Eq '^(Charging|Full)$' /sys/class/power_supply/battery/status
test "$(cat /sys/class/power_supply/battery/capacity)" -ge 50
df -k /data | awk 'NR==2 {ok=($4>@SPACE@)} END {exit !ok}'
# --- publish
tmp=@TMP@
cd ota
files='original manifest launcher air-service air-display appliance-guard.sh'
d=.usb-next
if ! absent "$d"; then
    test -d "$d"
    test ! -L "$d"
    (cd "$d" && rm -f $files keep)
    rmdir "$d"
fi
mkdir -m 700 "$d"
(cd "$tmp" && cp $files /data/.local-air/ota/.usb-next/)
chmod 700 "$d"/launcher "$d"/air-service "$d"/air-display
chmod 700 "$d"/original
chmod 600 "$d"/manifest "$d"/appliance-guard.sh
: >"$d/keep"
pin "$d/manifest" "$new"
(cd "$d" && sha256sum -c manifest >/dev/null)
for f in signed candidate; do absent "$f" || regular "$f"; done
for f in previous install trial disabled incoming; do absent "$f"; done
sync
# A pair downloaded over Wi-Fi gives way. Without its receipt the panel
# cannot install it, so a cut here leaves nothing half replaced.
if ! absent ready; then
    rm -f signed
    sync
    rm -rf ready
fi
mv "$d" ready
pin ready/manifest "$new"
pin ready/launcher @LAUNCHER@
absent ready/.usb-next
regular ready/keep
(cd ready && sha256sum -c manifest >/dev/null && sh -n launcher)
for f in $files; do regular "ready/$f"; done
for f in launcher air-service air-display; do test -x "ready/$f"; done
rm -f .usb-header .usb-candidate .usb-install
cp "$tmp/signed" .usb-header
pin .usb-header @HEADER@
echo "$new" >.usb-candidate
echo "$seq" >.usb-install
sync
mv -f .usb-header signed
mv -f .usb-candidate candidate
sync
for f in previous install trial disabled incoming; do absent "$f"; done
test "$(cat active)" = "$old"
pin ready/manifest "$new"
ln .usb-install install
rm -f .usb-install
sync
# --- cleanup
cd @TMP@
rm -f original manifest launcher air-service air-display appliance-guard.sh signed
rmdir @TMP@
