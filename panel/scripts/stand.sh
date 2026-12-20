#!/bin/sh
# A private CGS1 instance per run. Only the staged ARM executables are mounted.
set -eu
CDPATH= cd "$(dirname "$0")/../.."
mode=${1:-run}
case "$mode" in
    run|check|perf|calibrate) ;;
    *) echo "usage: $0 [run|check|perf|calibrate]" >&2; exit 2 ;;
esac
scenario=${SCENARIO:-warm}
speed=${SPEED:-1}
memory=${MEMORY:-220m}
# A 100 ms CFS period can stall several 16.7 ms frames in one go.
export LC_ALL=C
cpus=${CPUS:-0.70}
period=4000
# Keep smaller custom budgets usable with the kernel's 1 ms minimum quota.
if [ "$mode" != calibrate ] && awk -v cpu="$cpus" 'BEGIN {exit !(cpu < 0.25)}'; then
    period=100000
fi
quota_for() {
    awk -v cpu="$1" -v period="$period" 'BEGIN {
        if (cpu !~ /^[0-9]*[.]?[0-9]+$/ || cpu * period < 1000) exit 1
        printf "%.0f", cpu * period
    }' || { echo "CPUS must be a number of at least 0.01" >&2; return 1; }
}
quota=$(quota_for "$cpus")
target=target/armv7-unknown-linux-musleabihf/release
docker version --format 'Docker {{.Server.Version}}'
(cd station && sh scripts/arm-cargo.sh build --release --locked --offline --bin air-service --target-dir target)
if [ "$mode" = perf ] || [ "$mode" = calibrate ]; then
    examples="settings_scroll flip_clock"
else
    examples=stand
fi
set --
for example in $examples; do set -- "$@" --example "$example"; done
# Docker runs only static simulation examples, never the CGS1 LCD executable.
(cd station && sh scripts/arm-cargo.sh build --manifest-path ../panel/Cargo.toml \
    --release --locked --offline --target-dir ../panel/target "$@")
if [ "$mode" = run ]; then
    (cd panel && cargo build --manifest-path tools/desktop/Cargo.toml --target-dir target/desktop --release --locked --offline)
fi
bin=$(mktemp -d "$PWD/panel/target/stand.XXXXXX")
id=
cleanup() {
    if [ -n "$id" ]; then docker rm -f "$id" >/dev/null 2>&1 || true; fi
    rm -rf "$bin"
}
trap cleanup EXIT
trap 'exit 130' INT TERM HUP
cp "station/$target/air-service" "$bin/"
for example in $examples; do cp "panel/$target/examples/$example" "$bin/"; done
id=$(docker run -d --platform linux/arm/v7 --label cgs1.stand \
    --env QEMU_CPU=cortex-a7 --cpuset-cpus "${CPUSET:-0-3}" \
    --network none --read-only --cap-drop ALL --security-opt no-new-privileges \
    --memory "$memory" --memory-swap "$memory" --cpu-period "$period" --cpu-quota "$quota" \
    --tmpfs /tmp:rw,noexec,nosuid,size=110m --tmpfs /data:rw,noexec,nosuid,size=21m \
    --mount "type=bind,source=$bin,target=/app,readonly" \
    busybox:1.37 /app/air-service --simulate --db /data/history.sqlite3 \
    --scenario "$scenario" --speed "$speed")
echo "CGS1 · $scenario ×$speed · docker stats $id"
if ! docker exec "$id" sh -ec '
    for i in $(seq 1 50); do
        if wget -qO- -T 1 http://127.0.0.1:8787/v1/state 2>/dev/null | grep -q simulated; then exit 0; fi
        sleep 0.1
    done
    exit 1'; then
    docker logs "$id" >&2
    exit 1
fi
docker exec "$id" sh -ec '
    echo "$(uname -m) · QEMU_CPU=$QEMU_CPU · $(nproc) CPUs"
    cd /sys/fs/cgroup
    for f in memory.max memory.swap.max cpu.max; do echo "$f $(cat "$f")"; done
    df -k /data /tmp'
measure() {
    docker exec "$id" /app/settings_scroll >"$bin/frames"
    docker exec "$id" /app/flip_clock >>"$bin/frames"
    awk -v cpus="$1" -v verbose="$2" -v scores="$bin/scores" \
        -f panel/scripts/stand-perf.awk "$bin/frames"
}
case "$mode" in
    run) panel/target/desktop/release/local-air-preview --stand "$id" ;;
    check)
        docker exec "$id" /app/stand --check
        (cd panel && CGS1_STAND_ID="$id" cargo test --manifest-path tools/desktop/Cargo.toml \
            --target-dir target/desktop --release --locked --offline -- --ignored --exact stand::replay_lcd)
        ;;
    perf)
        measure "$cpus" 1
        ;;
    calibrate)
        for cpu in 4 0.75 0.70 0.65 0.60 0.55; do
            limit=$(quota_for "$cpu")
            docker update --cpu-quota "$limit" "$id" >/dev/null
            measure "$cpu" 0
        done
        sort -n "$bin/scores" | awk 'NR == 1 {print "Closest run: make stand CPUS=" $2}'
        ;;
esac
docker exec "$id" sh -c 'echo "memory.peak $(cat /sys/fs/cgroup/memory.peak)"'
