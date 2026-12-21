pub const FIXTURE: &str = r###"
set -eu
app=41 wd=42 wd_start=123
single() { test "$1" -gt 1; }
log() { echo "123.45 $*"; }
pidof() { test "$1" = SnowApp && echo 43; }
owns() { test "$1" = 43 && test ! -f no_ports; }
readlink() { test "$1" = fake/proc/43/exe && echo fake/data/bin/SnowApp; }
stamp() {
    case "$1" in
        42) echo 123;;
        43) if test -f replaced; then echo 457; else echo 456; fi;;
        *) echo probe;;
    esac
}
same() { test -n "$2" && test "$(stamp "$1")" = "$2"; }
state() {
    if test "$1" = "${probe:-}" && test ! -f hang; then echo Z
    elif test "$1" = 43 && test -f stopped; then echo T
    else echo S; fi
}
sleep() {
    case "$1" in
        0.1)
            # Only the blocked probe is polled more than once. Let it publish
            # its PID before virtual time can reach the kill.
            until grep -q . hang; do command sleep 0.01; done;;
        1)
            read -r up rest <uptime
            echo "$((${up%.*}+1)).00 0.00" >uptime
            if test -f replace_on_retry; then : >replaced; fi;;
        *) exit 92;;
    esac
}
date() { test "$1" = +%s && echo 200; }
stat() {
    test "$*" = "-c %Y dev.stop"
    cat dev.stop
}
signal() {
    test "$1" = -KILL && test "$2" = "$probe" && test -f hang &&
        test "$(cat hang)" = "$2" || exit 91
    command kill -KILL "$probe"
    wait "$probe" 2>/dev/null || :
}
"###;
pub const DISPLAY: &str = r###"#!/bin/sh
set -eu
echo "$*" >>calls
test "$#" = 1
case "$1" in
    --scanout) if test -e legacy; then exit 1; fi;;
    --inspect) test -e legacy; echo 'connectors=[connector::Handle(19)]'
               printf 'input=Some("fts_ts") ';;
    *) exit 99;;
esac
if test -e hang; then echo "$$" >hang; exec sleep 60; fi
if test -e replace; then : >replaced; fi
if test -e delay && test "$(awk 'END { print NR }' calls)" -lt "$(cat delay)"; then
    echo 'mode=None framebuffer=None'
else
    cat mode
fi
if test -e error; then exit 7; fi
"###;
pub const BASE: &[(&str, &str)] = &[
    ("uptime", "123.00 0.00"),
    ("fake/tmp/LCK..ttyS0", "43"),
    ("fake/data/etc/setting.ini", "pm25_enabled=false"),
    ("fake/data/co2", "551"),
    ("fake/proc/43/stat", "43 (SnowApp) S 42"),
    ("fake/sys/class/power_supply/battery/status", "Charging"),
    ("fake/sys/power/autosleep", "off"),
    ("fake/sys/class/graphics/fb0/virtual_size", "720,720"),
    ("fake/sys/class/graphics/fb0/state", "0"),
    ("fake/sys/class/graphics/fb0/bits_per_pixel", "32"),
    ("fake/sys/class/graphics/fb0/pan", "0,0"),
    ("fake/sys/class/graphics/fb0/rotate", "0"),
    ("fake/sys/class/graphics/fb0/stride", "2880"),
    ("fake/sys/class/backlight/rk28_bl/actual_brightness", "512"),
    ("fake/sys/class/backlight/rk28_bl/bl_power", "0"),
    ("air-display", "display_stub"),
    (
        "mode",
        "mode=Some((720, 720)) framebuffer=Some(framebuffer::Handle(18))",
    ),
];
pub type Case = (
    &'static str,
    &'static [(&'static str, Option<&'static str>)],
    &'static str,
    &'static str,
    bool,
);
pub const CASES: &[Case]=&[
("active",&[],"scanout=active fb=18 fb0=ready backlight=on brightness=512 bl_power=0 battery=Charging autosleep=off activation=immediate probes=1","s",true),
("legacy",&[("legacy",Some(""))],"scanout=active fb=18","si",true),
("no diagnostic",&[("air-display",None)],"activation=unavailable probes=0","",true),
("failed read",&[("error",Some("")),("legacy",Some(""))],"scanout=unknown","si",true),
("blocked ioctl",&[("hang",Some(""))],"activation=unavailable probes=1","s",true),
("bad output",&[("mode",Some("badmode=Some((720, 720)) framebuffer=Some(framebuffer::Handle(18))"))],"scanout=unknown","s",true),
("no mode",&[("mode",Some("mode=None framebuffer=None"))],"activation=pending probes=12","ssssssssssss",true),
("no binding",&[("mode",Some("mode=Some((720, 720)) framebuffer=None"))],"scanout=inactive","ssssssssssss",true),
("wrong size",&[("mode",Some("mode=Some((800, 480)) framebuffer=Some(framebuffer::Handle(18))"))],"scanout=mismatch","s",true),
("two records",&[("mode",Some("mode=Some((720, 720)) framebuffer=Some(framebuffer::Handle(18))\nmode=None framebuffer=None"))],"scanout=unknown","s",true),
("zero handle",&[("mode",Some("mode=Some((720, 720)) framebuffer=Some(framebuffer::Handle(0))"))],"scanout=unknown","s",true),
("late binding",&[("delay",Some("12"))],"activation=delayed probes=12","ssssssssssss",true),
("late stop",&[("mode",Some("mode=None framebuffer=None")),("dev.stop",Some("170"))],"activation=pending probes=3","sss",true),
("fb suspended",&[("fake/sys/class/graphics/fb0/state",Some("1"))],"scanout=active fb=18 fb0=mismatch","s",true),
("fb absent",&[("fake/sys/class/graphics/fb0/stride",None)],"scanout=active fb=18 fb0=unknown","s",true),
("dark",&[("fake/sys/class/backlight/rk28_bl/actual_brightness",Some("0"))],"backlight=off brightness=0","ssssssssssss",true),
("blanked",&[("fake/sys/class/backlight/rk28_bl/bl_power",Some("4"))],"backlight=off brightness=512 bl_power=4","ssssssssssss",true),
("no brightness",&[("fake/sys/class/backlight/rk28_bl/actual_brightness",None)],"backlight=unknown","s",true),
("recycled pid",&[("replace",Some(""))],"scanout=active","s",false),
("recycled before retry",&[("delay",Some("12")),("replace_on_retry",Some(""))],"activation=interrupted probes=1","s",false),
("stopped app",&[("stopped",Some(""))],"scanout=active","s",false),
("ports missing",&[("no_ports",Some(""))],"","",false),
];
