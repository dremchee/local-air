#!/bin/sh
# Full host verification, or ARM type checks on demand.
set -eu
cd "$(dirname "$0")/.."

run_tests() {
    if command -v cargo-nextest >/dev/null 2>&1; then
        cargo nextest run --offline --locked --no-fail-fast "$@"
    else
        cargo test --offline --locked --no-fail-fast "$@"
    fi
}

case "${1:-host}" in
    host)
        set --
        if [ "$(uname -s)" != Darwin ]; then
            set -- --exclude local-air-preview --exclude air-display
        fi
        run_tests --workspace "$@" --lib --bins --tests
        cargo test --offline --locked --workspace "$@" --doc
        if [ "$(uname -s)" != Darwin ]; then
            cargo test --offline --locked -p air-display --features device-assets,reset-sim \
                --lib -- web::backup_data web::ota web::diagnostics
        fi
        for script in tools/*.sh tools/tests/*.sh panel/scripts/*.sh station/scripts/*.sh \
            station/scripts/*/*.sh station/scripts/appliance/*.sh.in; do
            sh -n "$script"
        done
        sh tools/tests/adb.sh
        sh tools/tests/processes.sh
        npm run --prefix panel --silent check
        ;;
    arm)
        (cd station && sh scripts/arm-cargo.sh check --offline --locked --all-targets)
        (cd panel && sh scripts/arm-cargo.sh check --offline --locked --features device-assets --all-targets)
        (cd panel && sh scripts/arm-cargo.sh check --offline --locked --features gpu-lcd \
            --bin air-display --example gpu_bench)
        if [ "${STAND:-}" = 1 ]; then sh panel/scripts/stand.sh check; fi
        ;;
    *) echo "Usage: sh tools/check.sh [host|arm]" >&2; exit 2 ;;
esac
