#!/bin/sh
# Run in a private temporary directory with replay, replay.cjs and frames.
set -eu
umask 077
p=
cleanup() {
    if test -n "$p"; then
        kill "$p" 2>/dev/null || :
        wait "$p" 2>/dev/null || :
    fi
}
trap cleanup EXIT
trap 'exit 130' INT TERM HUP
measure() {
    label=$1
    shift
    : > output
    "$@" --hold < frames > output &
    p=$!
    attempt=0
    while [ "$attempt" -lt 100 ]; do
        attempt=$((attempt + 1))
        [ -s output ] && break
        kill -0 "$p" 2>/dev/null || break
        sleep 0.1
    done
    [ "$(cat output)" = '10000 4000000' ] || exit 1
    awk -v label="$label" '/^Pss:/ {p+=$2} /^Rss:/ {r+=$2} END {print label,"PSS",p,"RSS",r,"KiB"}' "/proc/$p/smaps"
    status=0
    wait "$p" || status=$?
    p=
    return "$status"
}
for round in 1 2 3; do
    measure Rust ./replay
    measure Node /usr/bin/node --optimize_for_size --max_semi_space_size=1 replay.cjs
done
