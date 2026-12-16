#!/bin/sh
# Host control over USB. No host process is needed after start.
set -eu
umask 077
cd "$(dirname "$0")/../.."
trial=dev
case "$*" in
    "report "*) test "$#" -eq 2 && test "$1" = report || exit 2;;
    start-battery) trial=dev-battery; set -- start;;
    start|status|stop|reload|check-update|check-screen) ;;
    *) echo 'usage: sh scripts/dev/dev.sh start|start-battery|status|stop|reload|check-screen|report /tmp/air-dev.XXXXXX' >&2; exit 2;;
esac
adb -d get-state | grep -qx device
remote() {
    adb -d shell "$1" | tr -d '\r'
}
valid_dir() {
    printf '%s\n' "$1" | grep -Eq '^/tmp/air-dev\.[a-zA-Z0-9]{6}$' && test "${#1}" -eq 19
}
report() {
    remote "cd $dir && test -f trial.log && {
    grep -E 'battery_guard |^battery (phase=|deadline |preflight=)' trial.log | tail -15
    tail -8 trial.log
    if grep -q ' restarted=' trial.log && ! grep -q ' return_display ' trial.log; then
        echo 'return_display scanout=unknown fb0=unknown backlight=unknown physical=unverified'
    fi
    for f in panel.log worker.health panel.health exit-code; do
        if test -s \$f; then echo \$f; tail -4 \$f; fi
    done; }"
}
if test "$1" = report; then
    dir=$2
    valid_dir "$dir" || exit 2
    remote "cd $dir && test -f trial.log && echo FOUND" | grep -qx FOUND
    report
    exit 0
fi
dir=$(remote 'for d in /tmp/air-dev.??????; do
    if test -f "$d/trial.log" && ! test -s "$d/exit-code"; then echo "$d"; fi
done')
if test -n "$dir"; then
    valid_dir "$dir" || { echo "Unexpected session paths: $dir" >&2; exit 1; }
    echo "$dir"
    if test "$1" = start; then echo "Session already present" >&2; exit 1; fi
elif test "$1" != start; then
    remote 'echo "No development session. SnowApp PID=$(pidof SnowApp)"'
    exit 1
fi

target=armv7-unknown-linux-musleabihf
build_display() {
    (cd ../panel && cargo build --target "$target" --release --locked --offline)
}
# A second full renderer can exhaust the CGS1 while the panel is live.
# Keep the preview on the host. Only test DRM binding in the staged ARM build.
preview_update() (
    set -eu
    cd ../panel
    cargo build --release --locked --offline
    out=$(mktemp -d target/reload.XXXXXX)
    trap 'rm -f "$out"/*.json "$out"/history/*.png "$out"/mqtt/*.png; rmdir "$out/history" "$out/mqtt" "$out" 2>/dev/null || :' EXIT
    for route in v1/state v1/history/24h v1/history/30d health; do
        remote "curl -fsS -m 3 http://127.0.0.1:18787/$route" >"$out/${route##*/}.json"
    done
    target/release/air-display --history-preview "$out/state.json" "$out/24h.json" "$out/30d.json" "$out/history"
    target/release/air-display --mqtt-preview "$out/health.json" "$out/mqtt"
)
generation=
case "$1" in
    check-screen)
        remote "cd $dir && test ! -f dev.stop && test ! -f panel.reload && grep -q ' mode=Active ' panel.health &&
            rm -f screen.result && : >screen.check && echo REQUESTED" | grep REQUESTED
        for n in $(seq 1 6); do
            sleep 1
            result=$(remote "cd $dir && test -s screen.result && cat screen.result")
            if test -n "$result"; then
                echo "$result"
                case "$result" in PASS*) exit 0;; *) exit 1;; esac
            fi
        done
        remote "cd $dir && rm -f screen.check"
        exit 1;;
    reload|check-update)
        current=$(remote "cd $dir && sed -n 's/.* generation=\([0-9]*\)$/\1/p' panel.health")
        case "$current" in ''|*[!0-9]*) echo "No reload-capable display running" >&2; exit 1;; esac
        generation=$((current+1))
        build_display
        preview_update
        file="../panel/target/$target/release/air-display"
        sha=$(shasum -a 256 "$file" | awk '{print $1}')
        remote "cd $dir && test ! -e dev.stop && test ! -e exit-code && mkdir update && echo STAGING" | grep STAGING
        cleanup_update() {
            remote "cd $dir/update && rm -f air-display frames/*.png && { test ! -d frames || rmdir frames; } && rmdir $dir/update" >/dev/null || :
        }
        trap cleanup_update EXIT
        adb -d push "$file" "$dir/update/"
        remote "cd $dir/update && sha256sum air-display" | grep -q "^$sha "
        remote "cd $dir/update && chmod 700 air-display && ./air-display --scanout" |
            grep -E '^mode=Some\(\(720, 720\)\) framebuffer=Some\(framebuffer::Handle\([1-9][0-9]*\)\)$'
        echo CHECKED
        if test "$1" = check-update; then exit 0; fi
        remote "cd $dir && test ! -e dev.stop && test ! -e exit-code && test ! -e panel.reload &&
            grep -q ' generation=$current$' panel.health && mv update/air-display panel.reload && echo RELOADING" | grep RELOADING
        ;;
    start)
        sh scripts/arm-cargo.sh build --release --locked --offline
        build_display
        trial_scripts=$(mktemp -d target/trial-scripts.XXXXXX)
        trap 'rm -f "$trial_scripts/co2-trial.sh"; rmdir "$trial_scripts"' EXIT
        sh ../tools/run.sh paths render scripts/dev/co2-trial.sh > "$trial_scripts/co2-trial.sh"
        set -- "target/$target/release/local-air" "../panel/target/$target/release/air-display" "$trial_scripts/co2-trial.sh"
        dir=$(remote 'test -x /usr/bin/setsid && test -f /data/bin/SnowApp && umask 077 && mktemp -d /tmp/air-dev.XXXXXX')
        valid_dir "$dir"
        echo "$dir"
        adb -d push "$@" "$dir/"
        for f in "$@"; do
            sha=$(shasum -a 256 "$f" | awk '{print $1}')
            remote "sha256sum $dir/${f##*/}" | grep -q "^$sha "
        done
        remote "cd $dir && chmod 700 local-air air-display && umask 077 && {
            setsid sh -c 'sh co2-trial.sh $trial; status=\$?
                if test ! -e pm25.dirty && test ! -e pm25.failed; then rm -f local-air; fi
                rm -f air-display
                echo \$status >exit-code' </dev/null >trial.log 2>&1 &
            sleep 0.3; test -f trial.log && echo DETACHED
        }" | grep DETACHED
        ;;
    stop)
        remote "cd $dir && test -f armed && : >dev.stop && echo STOPPING" | grep STOPPING
        for n in $(seq 1 36); do
            if remote "test -s $dir/exit-code && echo DONE" | grep -q DONE; then
                report
                remote "cd $dir && grep -qx 0 exit-code && test ! -e pm25.failed && test ! -e pm25.dirty && grep -q ' restarted=' trial.log && pidof SnowApp && echo RESTORED" | grep RESTORED
                exit 0
            fi
            sleep 1
        done
        report
        exit 1;;
esac

# Check for two different samples, including after reconnecting the host.
first=
for n in $(seq 1 18); do
    sample=$(remote "cd $dir && if test -s exit-code || test -f restored; then echo ENDED
        elif test -s worker.health && test -s panel.health && grep -q '^verified DRM' panel.log; then
            if test -z '$generation' || grep -q ' generation=$generation$' panel.health; then
                read -r sample rest <panel.health && echo \$sample
            fi
        fi")
    case "$sample" in
        ENDED) break;;
        sample=*)
            if test -n "$first" && test "$sample" != "$first"; then
                remote "cd $dir && cat worker.health panel.health"
                exit 0
            fi
            first=$sample;;
    esac
    sleep 1
done
report
exit 1
