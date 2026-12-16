pub const FIXTURE: &str = r###"
set -eu
umask 077
trial=dev mode=live battery_trial=true
battery_deadline= stop_deadline= returned=false now=100
log() { echo "$*" >>trace; }
deny() { if "$@"; then echo "unexpected success: $*" >&2; exit 1; fi; }
clean() {
    test ! -e dev.stop
    test ! -L dev.stop
    test -z "$stop_deadline"
}
rejected_arm() {
    : >armed
    deny arm_battery
    test -z "${LOCAL_AIR_BATTERY_TRIAL:-}"
}
discharge() {
    echo Discharging >battery.status
    battery_watch
    test "$battery_deadline" = 700
    test "$returned" = false
    clean
}
stop_at() {
    now=$1
    battery_watch
    test -f dev.stop
    test ! -L dev.stop
    test ! -s dev.stop
    test "$stop_deadline" = "$((now+12))"
}
echo Full >battery.status
echo 80 >battery.capacity
echo 1 >battery.present
echo Good >battery.health
echo off >autosleep
"###;
pub const WORKER: &str = r###"#!/bin/sh
set -eu
test "$#" = 1
echo "$1" >>calls
case "$1" in
    --help)
        if test -e legacy; then echo '--probe-co2'; else echo '--battery-check'; fi;;
    --battery-check) test ! -e rejected;;
    --verify-export) test "$LOCAL_AIR_BATTERY_TRIAL" = 1;;
    *) exit 99;;
esac
"###;
pub const CASES: &[(&str, &str, &str, &[&str])] = &[
    (
        "preflight",
        r##"battery_preflight; test ! -e battery.ready; clean"##,
        "--help --battery-check",
        &[],
    ),
    (
        "arm twice",
        r##"
        battery_preflight
        : >armed
        arm_battery
        worker_stub --verify-export
        deny arm_battery
        test "$(cat battery.ready)" = 600
        clean
    "##,
        "--help --battery-check --help --battery-check --verify-export",
        &[],
    ),
    (
        "missing arm",
        r##"deny arm_battery; test ! -e battery.ready"##,
        "",
        &[],
    ),
    (
        "linked arm",
        r##": >real; ln -s real armed; deny arm_battery; test ! -e battery.ready"##,
        "",
        &[],
    ),
    (
        "dirty PM",
        r##"echo old >pm25.dirty; rejected_arm; test "$(cat pm25.dirty)" = old; rm pm25.dirty"##,
        "",
        &[],
    ),
    ("failed PM", r##": >pm25.failed; rejected_arm"##, "", &[]),
    (
        "bad arm",
        r##"ln -s missing armed; deny arm_battery; test ! -e battery.ready"##,
        "",
        &[],
    ),
    (
        "directory ticket",
        r##"mkdir battery.ready; rejected_arm; test -d battery.ready"##,
        "",
        &[],
    ),
    (
        "late PM request",
        r##"battery_preflight; : >pm25.ready; rejected_arm; test ! -e battery.ready"##,
        "--help --battery-check",
        &[],
    ),
    (
        "old binary",
        r##": >legacy; rejected_arm; test ! -e battery.ready"##,
        "--help",
        &[],
    ),
    (
        "worker refusal",
        r##": >rejected; rejected_arm; test ! -e battery.ready"##,
        "--help --battery-check",
        &[],
    ),
    (
        "repeat check",
        r##"battery_preflight; : >rejected; rejected_arm; test ! -e battery.ready"##,
        "--help --battery-check --help --battery-check",
        &[],
    ),
    (
        "no opt-in",
        r##"battery_trial=false; rejected_arm"##,
        "",
        &[],
    ),
    ("non-dev", r##"trial=station; rejected_arm"##, "", &[]),
    ("rehearsal", r##"mode=dev-stop; rejected_arm"##, "", &[]),
    (
        "existing ticket",
        r##"echo old >battery.ready; rejected_arm; test "$(cat battery.ready)" = old"##,
        "",
        &[],
    ),
    (
        "waiting",
        r##"
        echo 100 >battery.capacity
        battery_watch
        now=50000
        echo Charging >battery.status
        echo 31 >battery.capacity
        battery_watch
        test -z "$battery_deadline"
        clean
    "##,
        "",
        &[],
    ),
    (
        "discharge and cleanup boundaries",
        r##"
        discharge
        now=699
        battery_watch
        clean
        stop_at 700
        echo Full >battery.status
        now=711
        battery_watch
        test "$stop_deadline" = 712
        test "$returned" = false
        now=712
        deny battery_watch
    "##,
        "",
        &[
            "battery_guard started charge=80 deadline=700",
            "battery_guard stop=timeout",
        ],
    ),
    (
        "replug on boundary",
        r##"
        discharge
        now=700
        echo Charging >battery.status
        battery_watch
        now=8000
        echo Full >battery.status
        battery_watch
        test "$returned" = true
        clean
    "##,
        "",
        &[
            "battery_guard started charge=80 deadline=700",
            "battery_guard returned charge=80",
        ],
    ),
    (
        "second discharge",
        r##"
        discharge
        now=101
        echo Full >battery.status
        battery_watch
        echo Discharging >battery.status
        stop_at 102
        test "$battery_deadline" = 700
    "##,
        "",
        &[
            "battery_guard started charge=80 deadline=700",
            "battery_guard returned charge=80",
            "battery_guard stop=second_discharge",
        ],
    ),
    (
        "foreign stop",
        r##"
        discharge
        echo foreign >dev.stop
        now=700
        battery_watch
        test "$(cat dev.stop)" = foreign
        test "$stop_deadline" = 712
    "##,
        "",
        &[
            "battery_guard started charge=80 deadline=700",
            "battery_guard stop=timeout",
        ],
    ),
    (
        "linked foreign stop",
        r##"
        echo foreign >ticket
        ln -s ticket dev.stop
        echo 29 >battery.capacity
        battery_watch
        test -L dev.stop
        test "$(cat ticket)" = foreign
    "##,
        "",
        &["battery_guard stop=charge"],
    ),
    (
        "dangling stop",
        r##"
        ln -s missing dev.stop
        echo 30 >battery.capacity
        deny battery_watch
        test -L dev.stop
        test ! -e missing
    "##,
        "",
        &["battery_guard stop=charge"],
    ),
    (
        "dangling pm25.ready",
        r##"ln -s missing pm25.ready; rejected_arm; test -L pm25.ready; test ! -e missing"##,
        "",
        &[],
    ),
    (
        "dangling shutdown.token",
        r##"ln -s missing shutdown.token; rejected_arm; test -L shutdown.token; test ! -e missing"##,
        "",
        &[],
    ),
    (
        "dangling battery.ready",
        r##"ln -s missing battery.ready; rejected_arm; test -L battery.ready; test ! -e missing"##,
        "",
        &[],
    ),
    (
        "conflict pm25.ready",
        r##": >pm25.ready; rejected_arm; test ! -e battery.ready"##,
        "",
        &[],
    ),
    (
        "conflict shutdown.token",
        r##": >shutdown.token; rejected_arm; test ! -e battery.ready"##,
        "",
        &[],
    ),
    (
        "reserve",
        r##"discharge; echo 30 >battery.capacity; stop_at 101"##,
        "",
        &[
            "battery_guard started charge=80 deadline=700",
            "battery_guard stop=charge",
        ],
    ),
    (
        "overfull",
        r##"discharge; echo 101 >battery.capacity; stop_at 101"##,
        "",
        &[
            "battery_guard started charge=80 deadline=700",
            "battery_guard stop=charge",
        ],
    ),
    (
        "negative",
        r##"discharge; echo -1 >battery.capacity; stop_at 101"##,
        "",
        &[
            "battery_guard started charge=80 deadline=700",
            "battery_guard stop=capacity",
        ],
    ),
    (
        "garbled",
        r##"discharge; echo 90% >battery.capacity; stop_at 101"##,
        "",
        &[
            "battery_guard started charge=80 deadline=700",
            "battery_guard stop=capacity",
        ],
    ),
    (
        "multiline",
        r##"discharge; printf '80\n90\n' >battery.capacity; stop_at 101"##,
        "",
        &[
            "battery_guard started charge=80 deadline=700",
            "battery_guard stop=capacity",
        ],
    ),
    (
        "empty",
        r##"discharge; : >battery.capacity; stop_at 101"##,
        "",
        &[
            "battery_guard started charge=80 deadline=700",
            "battery_guard stop=capacity",
        ],
    ),
    (
        "not present",
        r##"discharge; echo 0 >battery.present; stop_at 101"##,
        "",
        &[
            "battery_guard started charge=80 deadline=700",
            "battery_guard stop=health",
        ],
    ),
    (
        "bad health",
        r##"discharge; echo Overheat >battery.health; stop_at 101"##,
        "",
        &[
            "battery_guard started charge=80 deadline=700",
            "battery_guard stop=health",
        ],
    ),
    (
        "autosleep enabled",
        r##"discharge; echo mem >autosleep; stop_at 101"##,
        "",
        &[
            "battery_guard started charge=80 deadline=700",
            "battery_guard stop=health",
        ],
    ),
    (
        "unknown",
        r##"discharge; echo Unknown >battery.status; stop_at 101"##,
        "",
        &[
            "battery_guard started charge=80 deadline=700",
            "battery_guard stop=unknown_power",
        ],
    ),
    (
        "not charging",
        r##"discharge; echo 'Not charging' >battery.status; stop_at 101"##,
        "",
        &[
            "battery_guard started charge=80 deadline=700",
            "battery_guard stop=unknown_power",
        ],
    ),
    (
        "missing capacity",
        r##"discharge; rm battery.capacity; stop_at 101"##,
        "",
        &[
            "battery_guard started charge=80 deadline=700",
            "battery_guard stop=capacity",
        ],
    ),
    (
        "missing present",
        r##"discharge; rm battery.present; stop_at 101"##,
        "",
        &[
            "battery_guard started charge=80 deadline=700",
            "battery_guard stop=health",
        ],
    ),
    (
        "missing health",
        r##"discharge; rm battery.health; stop_at 101"##,
        "",
        &[
            "battery_guard started charge=80 deadline=700",
            "battery_guard stop=health",
        ],
    ),
    (
        "missing autosleep",
        r##"discharge; rm autosleep; stop_at 101"##,
        "",
        &[
            "battery_guard started charge=80 deadline=700",
            "battery_guard stop=health",
        ],
    ),
    (
        "missing status",
        r##"discharge; rm battery.status; stop_at 101"##,
        "",
        &[
            "battery_guard started charge=80 deadline=700",
            "battery_guard stop=unknown_power",
        ],
    ),
];
