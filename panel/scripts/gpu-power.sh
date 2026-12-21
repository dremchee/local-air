#!/bin/sh
# Stage a bounded battery replay, or collect the finished run over USB.
set -eu
umask 077
cd "$(dirname "$0")/.."
. ../tools/adb.sh
case "${1:-}:$#" in
    --arm:1)
        sh scripts/gpu-bench.sh --load-build
        run=$(mktemp -d target/gpu-cross/power.XXXXXX)
        cp ../target/armv7-unknown-linux-gnueabihf/release/examples/gpu_bench "$run/ui-preview"
        dir=$(remote 'test -c /dev/mali && test -r /sys/class/power_supply/battery/current_now &&
            test -s /tmp/air-appliance/ready && test "$(cat /sys/class/power_supply/usb/online)" = 1 &&
            umask 077 && mktemp -d /tmp/air-ui.XXXXXX')
        session_dir ui "$dir"
        echo "$dir" >"$run/device"
        echo "Run: $run"
        adb_files push "$dir" "$run/ui-preview"
        # This adbd accepts a directory destination for push, but can abort
        # on a renamed destination file.
        cp scripts/gpu-power-device.sh "$run/run.sh"
        adb -d push "$run/run.sh" "$dir/"
        digest=$(shasum -a 256 <scripts/gpu-power-device.sh)
        remote_ok "cd $dir && digest=\$(sha256sum run.sh) &&
            test \"\${digest%% *}\" = ${digest%% *} && sh -n run.sh && chmod 700 ui-preview" VERIFIED
        remote "cd $dir || exit 1
            nohup setsid sh run.sh >load.log 2>&1 </dev/null &
            sleep 1"
        remote_ok "cd $dir && test \"\$(cat phase)\" = waiting && kill -0 \$(cat runner.pid)" WAITING
        ;;
    --fetch:2)
        run=$2
        case "$run" in target/gpu-cross/power.??????) ;; *) exit 2 ;; esac
        dir=$(cat "$run/device")
        session_dir ui "$dir"
        remote_log "$run/load.log" "cd $dir && cat load.log"
        remote_log "$run/samples" "cd $dir && cat samples"
        test "$(tail -1 "$run/load.log")" = GPU_POWER_OK || { echo 'Incomplete run' >&2; exit 1; }
        test -s "$run/samples"
        remote_ok "test ! -L $dir && cd $dir && test \"\$(cat phase)\" = complete &&
            rm ui-preview run.sh phase runner.pid samples load.log last && cd / && rmdir $dir" COLLECTED
        ;;
    *) echo 'Usage: sh scripts/gpu-power.sh --arm | --fetch target/gpu-cross/power.XXXXXX' >&2; exit 2 ;;
esac
