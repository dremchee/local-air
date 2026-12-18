#!/bin/sh
# One supervised LCD comparison. The boot selection is never changed.
set -eu
umask 077
cd "$(dirname "$0")/.."
test "$#" = 1 && test "$1" = --device || { echo 'Usage: sh scripts/gpu-lcd.sh --device' >&2; exit 2; }
sh scripts/gpu-bench.sh --lcd-build
. ../tools/adb.sh
root=/data/.local-air/appliance
panel=target/armv7-unknown-linux-gnueabihf/release/air-display
run=$(mktemp -d "$PWD/target/gpu-cross/lcd.XXXXXX")
echo "LCD run: $run"
cp "$panel" "$run/trial"
digest=$(shasum -a 256 < "$run/trial")
digest=${digest%% *}
work=$(remote 'cat /tmp/air-appliance/session')
case "$work" in /tmp/air-station.??????) ;; *) exit 1 ;; esac
case "${work#/tmp/air-station.}" in *[!0-9a-zA-Z]*) exit 1 ;; esac
previous=$(remote "cat $work/panel.version")
slot=$root/panels/$digest
guard="test \"\$(cat /tmp/air-appliance/session)\" = '$work' && cd $work"
case "$previous" in
    base) prior_path=$root/air-display ;;
    *[!0-9a-f]*) exit 1 ;;
    *) test "${#previous}" = 64
       prior_path=$root/panels/$previous/air-display
       adb -d pull "$prior_path" "$run/previous"
       sum=$(shasum -a 256 < "$run/previous")
       test "${sum%% *}" = "$previous" ;;
esac
sh ../tools/run.sh appliance-panel check --display "$run/trial"
remote_ok "$guard && test \"\$(cat panel.version)\" = $previous &&
    test \"\$(readlink /proc/\$(pidof air-display)/exe)\" = $prior_path &&
    test ! -e $slot && test ! -L $slot && test -c /dev/mali && test -r /usr/lib/libMali.so &&
    test ! -e gpu-lcd.log && test ! -L gpu-lcd.log && test ! -e gpu-lcd.request &&
    test ! -L gpu-lcd.request && test ! -e panel.lock &&
    umask 077 && set -C && echo $digest >gpu-lcd.request" ARMED

# The supervisor falls back to base on a failed trial. Verify its actual
# selection before asking for the previous release, including on failure.
status=0
sh ../tools/run.sh appliance-panel try --display "$run/trial" || status=1
active=$(remote "$guard && cat panel.version")
case "$active" in
    "$previous") ;;
    "$digest"|base)
        if test "$previous" = base; then
            sh ../tools/run.sh appliance-panel base
        else
            sh ../tools/run.sh appliance-panel try --display "$run/previous"
        fi ;;
    *) echo 'Panel changed outside this trial, inspect appliance status.' >&2; exit 1 ;;
esac
remote_log "$run/results.log" "$guard && cat gpu-lcd.log" GPU_LCD_OK || status=1
cat "$run/results.log"
remote_ok "$guard && test \"\$(cat panel.version)\" = $previous &&
    test ! -e panel.lock && test ! -e panel.request &&
    test \"\$(readlink /proc/\$(pidof air-display)/exe)\" = $prior_path &&
    { test ! -f gpu-lcd.request || { test \"\$(cat gpu-lcd.request)\" = $digest && rm gpu-lcd.request; }; } &&
    { test ! -f gpu-lcd.log || rm gpu-lcd.log; } &&
    { test ! -e $slot || { test ! -L $slot && cd $slot &&
        hash=\$(sha256sum air-display) && test \"\${hash%% *}\" = $digest &&
        rm air-display && cd .. && rmdir $digest; }; }" RESTORED
exit "$status"
