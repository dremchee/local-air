#!/bin/sh
# Read-only snapshot. Never read sensor values, Wi-Fi profiles, logs or MQTT secrets.
set -eu
snapshot=$(adb -d shell '
set -e
test -f /data/bin/SnowApp || exit 2
echo "=== Startup ==="
sha256sum /data/etc/init.d/start.sh /data/bin/watchdog.sh /data/bin/SnowApp
for name in SnowApp wpa_supplicant udhcpc miio_client miio_recv_line; do
    echo "$name $(pidof "$name" || echo absent)"
done
for path in /data/etc/arm_passed.txt /data/bin/SnowTestARM /data/.cgs1-ha/enabled /data/etc/miio/device.conf /data/etc/pm25_calibrate; do
    if test -e "$path"; then echo "present $path"; else echo "absent $path"; fi
done
echo "=== Current owners (point-in-time, not a lock) ==="
for fd in /proc/[0-9]*/fd/*; do
    target=$(readlink "$fd" 2>/dev/null) || continue
    case "$target" in
        /dev/ttyS0|/dev/ttyS2|/dev/input/event[012]|/dev/mali|/dev/i2c-3)
            proc=${fd%/fd/*}
            echo "$target $fd $(cat "$proc/comm" 2>/dev/null)" ;;
    esac
done
echo "=== Settings ==="
grep -E "^(co2_type|pm25_enabled|prepare_duration|brightness_value|night_enabled|night_start_minutes|night_end_minutes|screen_saver_interval|screen_off_charging_interval|screen_off_discharge_interval)=([0-9]+|true|false)$" /data/etc/setting.ini || :
echo "=== System ==="
for path in /sys/class/input/event*/device/name /sys/class/backlight/rk28_bl/brightness /sys/class/backlight/rk28_bl/max_brightness /sys/class/power_supply/battery/status /sys/class/power_supply/battery/capacity /sys/class/net/wlan0/operstate /sys/power/autosleep; do
    if test -r "$path"; then echo "$path $(cat "$path")"; fi
done
for path in /sys/devices/pwm-*/enable /sys/devices/pwm-sensor.27/pm25_rst /sys/devices/2005e000.i2c/i2c-3/3-0061/scd30_co2; do
    if test -e "$path"; then echo "present $path"; else echo "absent $path"; fi
done
echo "CGS1_INSPECT_COMPLETE"
')
printf '%s\n' "$snapshot" | tr -d '\r' | awk '{print} END{exit $0!="CGS1_INSPECT_COMPLETE"}'
