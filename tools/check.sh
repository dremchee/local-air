#!/bin/sh
# Full host verification, or ARM type checks on demand.
#
#   sh tools/check.sh [host [screen|rest]|arm]
#
# "screen" and "rest" are the two halves of the host checks. The release
# workflow runs them side by side on Linux. Only a Mac tests the simulator.
# "sh panel/scripts/preview-mac.sh --check" also replays a simulated day in it.
set -eu
cd "$(dirname "$0")/.."

run_tests() {
    if command -v cargo-nextest >/dev/null 2>&1; then
        cargo nextest run --offline --locked --no-fail-fast "$@"
    else
        cargo test --offline --locked --no-fail-fast "$@"
    fi
}

# Run the named tests. A filter that matches nothing would pass silently.
run_named() {
    names=$1
    shift
    list=$(cargo test --offline --locked "$@" -- --include-ignored --list)
    for name in $names; do
        printf '%s\n' "$list" | grep -q "$name.*: test\$" || { echo "no test matches $name" >&2; exit 1; }
    done
    # shellcheck disable=SC2086
    cargo test --offline --locked "$@" -- --include-ignored $names
}

case "${1:-host}" in
    host)
        part=${2:-all}
        case $part in
            all) set -- --workspace ;;
            screen) set -- -p air-display -p local-air-preview ;;
            rest) set -- --workspace --exclude air-display --exclude local-air-preview ;;
            *) echo "unknown part: $part" >&2; exit 2 ;;
        esac
        if [ "$(uname -s)" != Darwin ]; then
            case $part in
                all) set -- --workspace --exclude local-air-preview ;;
                screen) set -- -p air-display ;;
            esac
        fi
        run_tests "$@" --lib --bins --tests
        cargo test --offline --locked "$@" --doc
        if [ "$part" != rest ]; then
            # The panel runs the example add-ons as processes of their own.
            cargo build --offline --locked -p air-addon --examples
            # One at a time: Linux does not start a file that another test still
            # holds open for writing.
            cargo test --offline --locked -p air-display --test addon -- --ignored --test-threads 1
            # These import a backup into the real database of the collector.
            run_named "actual_station_archive_round_trip an_import_never_disturbs http_requires_origin" \
                -p air-display --features reset-sim --lib
        fi
        [ "$part" != screen ] || exit 0
        # A private copy of the stock firmware, only on some computers.
        if [ -e backups/2026-12-14_00-47-49/SnowApp ]; then
            run_named assets::backup_round_trip -p cgs1-display-tools
        fi
        for script in tools/*.sh tools/tests/*.sh panel/scripts/*.sh station/scripts/*.sh \
            station/scripts/*/*.sh station/scripts/appliance/*.sh.in; do
            sh -n "$script"
        done
        sh tools/tests/adb.sh
        sh tools/tests/processes.sh
        npm run --prefix panel --silent check
        # A release signs the USB update commands, so test them before it. The
        # signed copy belongs to the site and may be absent here.
        env -u CI node --experimental-strip-types --test --test-reporter=dot \
            site/.vitepress/theme/usb-update.test.mjs
        ;;
    arm)
        # Match the shipping panel. Dev dependencies include SQLite for crash tests.
        panel_deps=$(cargo tree --offline --locked --target armv7-unknown-linux-gnueabihf \
            -p air-display --features device-assets --edges normal --prefix none)
        if printf '%s\n' "$panel_deps" | grep -q '^libsqlite3-sys '; then
            echo "SQLite belongs only in the ARM service" >&2
            exit 1
        fi
        (cd station && sh scripts/arm-cargo.sh check --offline --locked --all-targets)
        (cd panel && sh scripts/arm-cargo.sh check --offline --locked --features device-assets --all-targets)
        (cd panel && sh scripts/arm-cargo.sh check --offline --locked --features gpu-lcd \
            --bin air-display --example gpu_bench)
        if [ "${STAND:-}" = 1 ]; then sh panel/scripts/stand.sh check; fi
        ;;
    *) echo "Usage: sh tools/check.sh [host [screen|rest]|arm]" >&2; exit 2 ;;
esac
