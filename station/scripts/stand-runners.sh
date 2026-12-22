#!/bin/sh
# Independent sensor runners on the virtual CGS1: ARMv7 under QEMU with the
# stand's CPU and memory budget. Real threads, scripted sensors, real SQLite.
# The whole library suite and the Wi-Fi driver tests then run on ARM without the CPU quota: the
# supervisor tests use host-sized timeouts and run shell scripts from /tmp.
set -eu
umask 077
CDPATH= cd "$(dirname "$0")/.."
docker version --format 'Docker {{.Server.Version}}'
mkdir -p target
dir=$(mktemp -d "$PWD/target/stand-runners.XXXXXX")
trap 'rm -rf "$dir"' EXIT
build() {
    sh scripts/arm-cargo.sh test --release --locked --offline -p "$1" --lib --no-run \
        --message-format=json >"$dir/build.jsonl"
    # --lib must produce a single test binary.
    bin=$(sed -n 's/.*"executable":"\([^"]*\)".*/\1/p' "$dir/build.jsonl")
    test -x "$bin"
    rm "$dir/build.jsonl"
    cp "$bin" "$dir/$1"
}
build air-service
build air-wifi
run() {
    quota=$1
    tests=$2
    shift 2
    docker run --rm --platform linux/arm/v7 --env QEMU_CPU=cortex-a7 --cpuset-cpus 0-3 \
        --network none --read-only --cap-drop ALL --security-opt no-new-privileges \
        --memory 220m --memory-swap 220m --cpu-period 4000 --cpu-quota "$quota" \
        --tmpfs /tmp:rw,exec,nosuid,size=110m \
        --mount "type=bind,source=$dir,target=/app,readonly" \
        busybox:1.37 "/app/$tests" "$@"
}
run 2800 air-service --ignored --exact --nocapture \
    live::direct::tests::stand_independent_runners_delays_hangs_and_quarter_boundary
run 16000 air-service
run 16000 air-wifi
