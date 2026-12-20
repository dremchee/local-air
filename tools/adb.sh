#!/bin/sh
# Host helpers for private CGS1 sessions. Callers use set -eu and umask 077.

adb_cr=$(printf '\r')

# Only for short replies. Check adb itself before normalizing CRLF.
remote() {
    adb_reply=$(adb -d shell "$1") || return 1
    case "$adb_reply" in
        *"$adb_cr"*) printf '%s\n' "$adb_reply" | sed "s/$adb_cr\$//" ;;
        *) printf '%s\n' "$adb_reply" ;;
    esac
}

# Some adbd versions do not propagate the remote exit status.
remote_ok() {
    adb_result=$(remote "$1 && echo $2") || return 1
    if test "$adb_result" != "$2"; then
        printf 'Expected %s from device, got %s\n' "$2" "$adb_result" >&2
        return 1
    fi
    echo "$2"
}

# Keep partial logs on disk for diagnosis, never in shell variables.
remote_log() {
    adb -d shell "$2" >"$1.raw" || return 1
    sed "s/$adb_cr\$//" "$1.raw" >"$1" || return 1
    rm -f "$1.raw" || return 1
    if test -n "${3:-}"; then
        test "$(tail -1 "$1")" = "$3"
    fi
}

session_dir() (
    export LC_ALL=C
    case "$1" in dev|trial|live|ui) ;; *) exit 1 ;; esac
    case "$2" in "/tmp/air-$1."??????) ;; *) exit 1 ;; esac
    case "${2#*.}" in *[!A-Za-z0-9]*) exit 1 ;; esac
)

# Hash before pushing. Use one push and one remote check for the entire batch.
# The verify mode compares a local copy with the original after adb pull.
adb_files() (
    export LC_ALL=C
    action=$1
    dest=$2
    shift 2
    test "$#" -gt 0 || exit 1
    case "$dest" in
        */update) session_dir dev "${dest%/update}" || exit 1 ;;
        *) kind=${dest#/tmp/air-}
           session_dir "${kind%%.*}" "$dest" || exit 1 ;;
    esac
    check="test ! -L $dest && cd $dest"
    for path do
        name=${path##*/}
        case "$name" in
            air-service|air-display|co2-trial.sh|ui-preview|state.json|24h.json|30d.json|health.json|samples.sqlite3) ;;
            *) exit 1 ;;
        esac
        test -f "$path" || exit 1
        sum=$(shasum -a 256 <"$path") || exit 1
        sum=${sum%% *}
        test "${#sum}" -eq 64 || exit 1
        case "$sum" in *[!0-9a-f]*) exit 1 ;; esac
        check="$check && test -f $name && test ! -L $name &&
            digest=\$(sha256sum $name) && test \"\${digest%% *}\" = $sum"
    done
    case "$action" in
        push) adb -d push "$@" "$dest/" || exit 1 ;;
        verify) ;;
        *) exit 1 ;;
    esac
    remote_ok "$check" VERIFIED >/dev/null
)
