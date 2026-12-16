pub const FIXTURE: &str = r###"
set -eu
trial=dev mode=live status=0 panel_status=0
wd=10 wd_start=11 app=12 app_start=13
log() { :; }
same() { test ! -f changed; }
state() { if test "$1" = "$wd"; then echo T; else echo Z; fi; }
pm25_clean() { test ! -e pm25.dirty && test ! -L pm25.dirty; }
cleanup_for_shutdown() {
    if ! pm25_clean; then
        echo cleanup >>trace
        test ! -e stalled || return 1
        rm pm25.dirty
    fi
}
check_db() { echo db >>trace; test ! -f corrupt; }
flush() {
    echo sync >>trace
    if test -e unexpected_dirty; then : >pm25.dirty; fi
    test ! -f sync_failed
}
record() { echo "$1" >>trace; test ! -f rejected; }
deny() { if "$@"; then echo "unexpected success: $*" >&2; exit 1; fi; }
echo 38c51089-e4d5-406d-b2fb-77cd081ec2ad >uuid
echo Charging >battery
echo stale >shutdown.request
arm_shutdown
test ! -e shutdown.request
confirm() { cat shutdown.token >shutdown.request; }
confirm
"###;
pub const CASES: &[(&str, &str, &str)] = &[
    (
        "charge",
        r##"claim_shutdown; shutdown_after_checkpoint; deny shutdown_after_checkpoint"##,
        "db sync charge",
    ),
    (
        "full",
        r##"echo Full >battery; claim_shutdown; shutdown_after_checkpoint"##,
        "db sync charge",
    ),
    (
        "battery",
        r##"echo Discharging >battery; claim_shutdown; shutdown_after_checkpoint"##,
        "db sync off",
    ),
    (
        "PM recovery",
        r##": >pm25.dirty; claim_shutdown; shutdown_after_checkpoint"##,
        "cleanup db sync charge",
    ),
    (
        "stalled PM",
        r##": >pm25.dirty; : >stalled; claim_shutdown; deny shutdown_after_checkpoint"##,
        "cleanup",
    ),
    (
        "PM reappeared",
        r##": >unexpected_dirty; claim_shutdown; deny shutdown_after_checkpoint"##,
        "db sync",
    ),
    (
        "previous PM failure",
        r##": >pm25.failed; claim_shutdown; deny shutdown_after_checkpoint"##,
        "db sync",
    ),
    (
        "unknown",
        r##"echo Unknown >battery; claim_shutdown; deny shutdown_after_checkpoint"##,
        "db sync",
    ),
    (
        "failed worker",
        r##"claim_shutdown; status=1; deny shutdown_after_checkpoint"##,
        "",
    ),
    (
        "failed panel",
        r##"claim_shutdown; panel_status=137; deny shutdown_after_checkpoint"##,
        "",
    ),
    (
        "corrupt archive",
        r##"claim_shutdown; : >corrupt; deny shutdown_after_checkpoint"##,
        "db",
    ),
    (
        "sync failure",
        r##"claim_shutdown; : >sync_failed; deny shutdown_after_checkpoint"##,
        "db sync",
    ),
    (
        "changed owner",
        r##"claim_shutdown; : >changed; deny shutdown_after_checkpoint"##,
        "db sync",
    ),
    (
        "timed out",
        r##"claim_shutdown; : >timed_out; deny shutdown_after_checkpoint"##,
        "db sync",
    ),
    (
        "normal stop",
        r##": >dev.stop; deny claim_shutdown; deny shutdown_after_checkpoint"##,
        "",
    ),
    (
        "host cancellation",
        r##"claim_shutdown; : >dev.stop; deny shutdown_after_checkpoint"##,
        "",
    ),
    ("rehearsal", r##"trial=dev-stop; deny claim_shutdown"##, ""),
    ("reload", r##": >panel.reload; deny claim_shutdown"##, ""),
    (
        "stale",
        r##"echo ffffffff-e4d5-406d-b2fb-77cd081ec2ad >shutdown.request; deny claim_shutdown"##,
        "",
    ),
    (
        "partial",
        r##"printf "%s" "$shutdown_id" >shutdown.request; deny claim_shutdown"##,
        "",
    ),
    (
        "symlink",
        r##"rm shutdown.request; ln -s shutdown.token shutdown.request; deny claim_shutdown"##,
        "",
    ),
    (
        "no retry",
        r##"claim_shutdown; : >rejected; deny shutdown_after_checkpoint; deny shutdown_after_checkpoint"##,
        "db sync charge",
    ),
];
