pub const FIXTURE: &str = r###"
set -eu
trial=dev mode=live worker_reaped=true panel=false
wd=101 wd_start=102 app=103 app_start=104 worker=105 worker_start=106
ui=107 ui_start=108
: >armed
log() { :; }
deny() { if "$@"; then echo "unexpected success: $*" >&2; exit 1; fi; }
sha256sum() {
    test "$1" = ./io
    if test -f bad_hash; then echo mismatch
    else echo c1c63f3c0d1aa31b6d144b55222b7eb8fdccd9986e675e1c34e737c6068c8bdd; fi
}
stamp() {
    case "$1" in
        "$wd") echo "$wd_start";;
        "$app") echo "$app_start";;
        "$ui") echo "$ui_start";;
        "$worker") echo "$worker_start";;
        *) if command kill -0 "$1" 2>/dev/null; then echo child; else return 1; fi;;
    esac
}
same() { test -n "$2" && test "$(stamp "$1")" = "$2"; }
state() {
    case "$1" in
        "$app") echo Z;;
        "$worker") if test -f zombie; then echo Z; else echo R; fi;;
        "$ui") if test "$attempts" -ge 95; then echo Z; else echo S; fi;;
        *) echo S;;
    esac
}
signal() {
    case "$1:$2" in
        "-CONT:$wd") echo resume >>trace;;
        "-KILL:$ui") echo forced-panel >>trace;;
        *)
            # This is the only permitted real signal. The PID belongs to
            # the local exec-sleep stub, not an arbitrary fixture argument.
            test "$1" = -KILL && test -f hang && test "$2" = "$cleaner" &&
                test "$2" = "$(cat child.pid)" || exit 5
            echo timeout >>trace
            command kill -KILL "$cleaner";;
    esac
}
sleep() {
    if test "$1" = 0.1; then
        echo tick >>polls
        # A blocked child must publish its PID before the poll limit expires.
        while test -f hang && test ! -s child.pid; do command sleep 0.01; done
        command sleep 0.01
    elif test "$panel" != true; then command sleep 0.05; fi
}
"###;
pub const STUB: &str = r###"#!/bin/sh
set -eu
if test "$1" = --help; then
    if test ! -f old; then echo --pm25-cleanup; fi
    exit 0
fi
test "$*" = "--pm25-cleanup 101 102 103 104"
test ! -f need_panel || test -e panel.stop
echo cleanup >>trace
if test -f hang; then echo "$$" >child.pid; exec sleep 60; fi
if test -f fail; then exit 7; fi
if test -f slow; then sleep 0.15; fi
if test ! -f leftover; then rm pm25.dirty; fi
"###;
pub const CASES: &[(&str, &str, &str)] = &[
    (
        "not armed",
        r##"rm armed; deny arm_pm25; test ! -e pm25.ready"##,
        "",
    ),
    (
        "old binary",
        r##": >old; deny arm_pm25; test ! -e pm25.ready"##,
        "",
    ),
    (
        "wrong utility",
        r##": >bad_hash; deny arm_pm25; test -z "${LOCAL_AIR_PM25_GUARD:-}""##,
        "",
    ),
    ("not a dev session", r##"trial=panel; deny arm_pm25"##, ""),
    (
        "explicit permission",
        r##"arm_pm25; test -f pm25.ready; test "$LOCAL_AIR_PM25_GUARD" = 1; resume exit"##,
        "resume",
    ),
    (
        "stale ticket",
        r##": >pm25.dirty; deny arm_pm25; resume exit; test -e pm25.failed"##,
        "resume",
    ),
    (
        "worker running",
        r##"arm_pm25; : >pm25.dirty; worker_reaped=false; mkdir worker; deny cleanup_for_shutdown"##,
        "",
    ),
    (
        "worker zombie",
        r##"arm_pm25; : >pm25.dirty; worker_reaped=false; mkdir worker; : >zombie; resume timer"##,
        "cleanup resume",
    ),
    (
        "hash changed",
        r##"arm_pm25; : >pm25.dirty; : >bad_hash; resume timer; test -e pm25.failed"##,
        "resume",
    ),
    (
        "confirmed stop",
        r##"arm_pm25; : >pm25.dirty; cleanup_for_shutdown; resume exit"##,
        "cleanup resume",
    ),
    (
        "failed helper",
        r##"arm_pm25; : >pm25.dirty; : >fail; deny cleanup_for_shutdown; resume exit; test -e pm25.failed"##,
        "cleanup resume",
    ),
    (
        "ticket remains",
        r##"arm_pm25; : >pm25.dirty; : >leftover; deny cleanup_for_shutdown; resume exit"##,
        "cleanup resume",
    ),
    (
        "helper timeout",
        r##"arm_pm25; : >pm25.dirty; : >hang; resume timer; test -e pm25.failed; test "$(wc -l <polls)" -eq 40"##,
        "cleanup timeout resume",
    ),
    (
        "Wi-Fi grace",
        r##"arm_pm25; : >wifi.active; panel=true; : >need_panel; : >pm25.dirty; resume exit"##,
        "cleanup resume",
    ),
    (
        "normal grace",
        r##"panel=true; resume exit"##,
        "forced-panel resume",
    ),
    (
        "parent vs timer",
        r##"arm_pm25; : >slow; : >pm25.dirty; resume exit & other=$!; resume timer; wait "$other""##,
        "cleanup resume",
    ),
];
