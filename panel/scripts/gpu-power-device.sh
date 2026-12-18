#!/bin/sh
# Runs in a private tmpfs directory on CGS1. Never changes the LCD, charger
# or power management. Sampling starts after USB disconnect.
set -eu
umask 077
supply=/sys/class/power_supply
bat=$supply/battery
work=$(cat /tmp/air-appliance/session)
pid=$(pidof air-display)
test -r "$work/panel.health"
test -r "/proc/$pid/stat"
test -x ./ui-preview
test ! -e samples
read -r capacity < "$bat/capacity"
test "$capacity" -ge 50
phase() {
    echo "$1" >next
    mv next phase
}
phase waiting
echo "$$" >runner.pid
for i in $(seq 1 300); do
    read -r status < "$bat/status"
    read -r usb < "$supply/usb/online"
    read -r ac < "$supply/ac/online"
    if test "$usb:$ac:$status" = 0:0:Discharging; then break; fi
    sleep 1
done
test "$usb:$ac:$status" = 0:0:Discharging || { phase timeout; exit 1; }

sample() {
    echo 'uptime phase battery usb ac current_uA voltage_uV capacity temp_dC brightness ticks rss_pages health'
    while test -r "/proc/$pid/stat"; do
        read -r t rest </proc/uptime
        read -r tag <phase
        read -r status < "$bat/status"
        read -r usb < "$supply/usb/online"
        read -r ac < "$supply/ac/online"
        read -r amps < "$bat/current_now"
        read -r volts < "$bat/voltage_now"
        read -r pct < "$bat/capacity"
        read -r temp < "$bat/temp"
        read -r light < /sys/class/backlight/rk28_bl/actual_brightness
        read -r record <"/proc/$pid/stat"
        set -- $record
        read -r health <"$work/panel.health"
        echo "$t $tag $status $usb $ac $amps $volts $pct $temp $light $((${14} + ${15})) ${24} $health"
        sleep 1
    done
}
sample >samples &
sampler=$!
finish() {
    code=$?
    kill "$sampler" 2>/dev/null || true
    wait "$sampler" || true
    if test "$code" -ne 0; then phase failed; fi
}
trap finish EXIT
phase settle
sleep 10
phase idle1
sleep 20
n=0
for backend in cpu mali mali cpu; do
    n=$((n+1))
    read -r status < "$bat/status"
    read -r pct < "$bat/capacity"
    read -r usb < "$supply/usb/online"
    read -r ac < "$supply/ac/online"
    test "$usb:$ac:$status" = 0:0:Discharging
    test "$pct" -ge 30
    kill -0 "$sampler"
    phase warmup
    { ./ui-preview "--load-$backend" && echo success; } | while read -r line; do
        read -r t rest </proc/uptime
        echo "$t $line"
        case "$line" in
            load_start*) phase "$backend$n" ;;
            load_end*) phase gap ;;
            success) echo "$n" >last ;;
        esac
    done
    test -s last
    test "$(cat last)" = "$n"
done
phase cooldown
sleep 5
phase idle2
sleep 20
kill -0 "$sampler"
phase complete
echo GPU_POWER_OK
