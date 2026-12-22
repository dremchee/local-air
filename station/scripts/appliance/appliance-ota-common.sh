# On-device journal. Only the display's verified staging code publishes install.
# Active is the commit point. A trial survives all renames until result is durable.
ota=@CGS_ROOT@/ota
root=@CGS_BIN@
start=/data/etc/init.d/start.sh
control=/tmp/air-appliance
regular() { test -f "$1" && test ! -L "$1"; }
directory() { test -d "$1" && test ! -L "$1"; }
absent() { test ! -e "$1" && test ! -L "$1"; }
pinned() {
    regular "$1" && hash=$(sha256sum "$1") && test "${hash%% *}" = "$2"
}
ota_bound() {
    regular "$start" && regular "$ota/dispatcher" && test "$start" -ef "$ota/dispatcher" &&
        pinned "$ota/public.key" @KEY@ && pinned "$ota/original" @ORIGINAL@ && cmp -s "$root/original" "$ota/original"
}
# Half a charge outlasts an update and a rollback, with or without a cable.
ota_power() {
    grep -Eq '^(Charging|Full|Discharging)$' /sys/class/power_supply/battery/status &&
        test "$(cat /sys/class/power_supply/battery/capacity)" -ge 50
}
valid() (
    directory "$1" && cd "$1" && regular "$2" &&
        test "$(wc -c <"$2")" -eq 65 && pinned manifest "$(cat "$2")" || exit 1
    for file in original air-service air-display appliance-guard.sh keep launcher; do
        regular "$file" || exit 1
    done
    test -x air-service && test -x air-display && test -x launcher &&
        pinned original @ORIGINAL@ && sha256sum -c manifest
)
record() {
    rm -f "$ota/.journal" && printf '%s\n' "$2" >"$ota/.journal" &&
        sync && mv -f "$ota/.journal" "$ota/$1" && sync
}
sequence() {
    regular "$1" && value=$(cat "$1") || return 1
    case "$value" in ''|0*|*[!0-9]*) return 1;; esac
    test "${#value}" -le 10 && test "$(wc -c <"$1")" -eq "$((${#value}+1))"
}
newer() {
    sequence "$ota/install" || return 1
    # Compare u32 outside the 32-bit shell's signed integer arithmetic.
    awk -v candidate="$value" 'BEGIN {exit !(candidate <= 4294967295)}' || return 1
    absent "$ota/result" && return 0
    regular "$ota/result" && awk -v candidate="$value" '
        /^(installed|rolled_back) [1-9][0-9]*$/ {ok=candidate+0 > $2+0}
        END {exit !(NR==1 && ok)}' "$ota/result"
}
# Never clear a live slot in place. Interrupted cleanup is safe to repeat.
clean_trash() {
    # This private slot can contain USB trial panels as well as the seven
    # boot files. The dispatcher excludes nested mounts before any rename.
    absent "$ota/trash" || { directory "$ota/trash" && rm -rf "$ota/trash"; }
}
retire() {
    absent "$1" && return 0
    directory "$1" && clean_trash && mv "$1" "$ota/trash" && sync || return 1
    clean_trash || :
}
finish_trial() {
    sequence "$ota/trial" && record result "$1 $value" &&
        rm -f "$ota/trial" && sync
}
# Failure to reclaim an inactive slot must never prevent a confirmed boot.
reclaim() {
    retire "$1" || :
}
