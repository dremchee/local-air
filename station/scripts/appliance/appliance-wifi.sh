# The supervisor owns wpa_supplicant and DHCP. The CGS1 may leave the saved
# home profile disabled on disk. Activate that exact profile in RAM once.
# Return 1 to retry later. Never sleep while holding the panel's lock.
restore_wifi_once() {
    /usr/bin/flock -n 8 || return 1
    restore_wifi_locked
}
# The Rust supervisor already holds wifi.lock when it replaces a failed
# supplicant. Do not lock it twice or wait for the control socket here.
restore_wifi_locked() {
    test ! -e "$control/result" && test ! -e "$control/returned" &&
        test ! -e "$work/return.request" && test ! -e "$work/station.stop" &&
        test ! -e "$work/shutdown.request" || return 0
    test ! -e "$work/wifi.pending" && test ! -L "$work/wifi.pending" || return 1
    test ! -e "$work/wifi.active" && test ! -L "$work/wifi.active" || return 0
    # The panel writes the exact bytes [] after forgetting the last profile.
    # Leave saved or unreadable local profiles exclusively to the panel.
    local_profiles=@CGS_WIFI@
    test ! -L "$local_profiles" || return 0
    if test -e "$local_profiles"; then
        test -f "$local_profiles" && test "$(wc -c <"$local_profiles")" -eq 2 &&
            grep -Fxq '[]' "$local_profiles" || return 0
    fi
    state=$("$cli" -i wlan0 status 2>/dev/null | sed -n 's/^wpa_state=//p')
    case "$state" in
        COMPLETED) return 0;;
        DISCONNECTED|INACTIVE|SCANNING) ;;
        *) return 1;;
    esac
    id=$("$cli" -i wlan0 list_networks 2>/dev/null | awk -F '\t' '
        NR == FNR { if (/^ssid=/) { saved=substr($0,6); keys++ } next }
        $1 ~ /^[0-9]+$/ {
            if ($4 ~ /CURRENT/) active=1
            if ("x" $2 == "x" saved) {
                count++
                if ($4 == "[DISABLED]") id=$1
            }
        }
        END {if (!active && keys==1 && saved!="" && count==1 && id ~ /^[0-9]+$/) print id}
    ' "$config" -)
    case "$id" in ''|*[!0-9]*) return 1;; esac
    test ! -e "$control/result" && test ! -e "$control/returned" &&
        test ! -e "$work/return.request" && test ! -e "$work/station.stop" &&
        test ! -e "$work/shutdown.request" || return 0
    case "$("$cli" -i wlan0 status 2>/dev/null | sed -n 's/^wpa_state=//p')" in
        DISCONNECTED|INACTIVE|SCANNING)
            reply=$("$cli" -i wlan0 enable_network "$id" 2>/dev/null) || return 1
            test "$reply" = OK || return 1
            return 0;;
        COMPLETED) return 0;;
    esac
    return 1
}
restore_saved_wifi() {
    config=/data/etc/wifi/wifi.conf
    cli=/usr/sbin/wpa_cli
    test -f "$config" && test -x "$cli" || return 0
    tries=0
    while test "$tries" -lt 60; do
        tries=$((tries+1))
        sleep 2
        test ! -e "$control/result" && test ! -e "$control/returned" || return 0
        test -f "$control/session" && test ! -L "$control/session" || continue
        work=$(cat "$control/session") || continue
        case "$work" in /tmp/air-station.??????) ;; *) continue;; esac
        case "${work#/tmp/air-station.}" in *[!a-zA-Z0-9]*) continue;; esac
        test -d "$work" && test ! -L "$work" && test -f "$work/wifi.lock" &&
            test ! -L "$work/wifi.lock" || continue
        restore_wifi_once 8<"$work/wifi.lock" && return 0
    done
    return 0
}
