#!/bin/sh
# Run every offline check before a commit. Needs no CGS1 and no network.
# STAND=1 also runs the Docker stand check. Every step runs, failures are listed at the end.
# Projects with separate target directories run side by side, each group in
# order. Each step's output goes to a log, printed in full when it fails.
# SERIAL=1 runs every step in order with its output on the terminal.
set -u
root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"

logs=$(mktemp -d "${TMPDIR:-/tmp}/local-air-check.XXXXXX")
trap 'rm -rf "$logs"' EXIT
serial=${SERIAL:-}
step() {
    name=$1
    shift
    start=$(date +%s)
    if test -n "$serial"; then
        printf '\n==> %s\n' "$name"
        "$@"
    else
        log="$logs/$(printf '%s' "$name" | tr -c 'A-Za-z0-9\n' '-').log"
        "$@" >"$log" 2>&1
    fi
    status=$?
    if test "$status" = 0; then
        printf '<== %s ok (%ss)\n' "$name" "$(($(date +%s) - start))"
    else
        if test -z "$serial"; then
            printf '\n==> %s\n' "$name"
            cat "$log"
        fi
        printf '<== %s FAILED\n' "$name"
        printf '  %s\n' "$name" >>"$logs/failed"
    fi
}

# Run a group of steps in the background unless SERIAL is set.
group() {
    if test -n "$serial"; then
        "$@"
    else
        "$@" &
    fi
}

in_dir() {
    dir=$1
    shift
    (cd "$dir" && "$@")
}

panel_tests() {
    if ! test -d panel/private; then
        echo 'panel/private is missing: it is not stored in git, copy it from the backup.' >&2
        return 1
    fi
    in_dir panel cargo test --offline --locked
}

web_check() {
    if ! test -d panel/node_modules; then
        echo 'Run npm ci in panel first.' >&2
        return 1
    fi
    in_dir panel npm run --silent check
}

host_scripts() {
    for script in tools/*.sh tools/tests/*.sh panel/scripts/*.sh station/scripts/*.sh \
        station/scripts/*/*.sh station/scripts/appliance/*.sh.in; do
        sh -n "$script" || return 1
    done
    sh tools/tests/adb.sh && sh tools/tests/processes.sh
}

station_group() {
    step 'station tests' in_dir station cargo test --offline --locked
    step 'station ARM build' in_dir station sh scripts/arm-cargo.sh check --offline --locked --all-targets
}

panel_group() {
    step 'panel tests' panel_tests
    step 'Mali panel build' in_dir panel sh scripts/arm-cargo.sh build --offline --release --locked --features device-assets --bin air-display --target-dir target
    step 'panel ARM build' in_dir panel sh scripts/arm-cargo.sh check --offline --locked --features device-assets --all-targets
}

shared_group() {
    step 'tools and shared crates tests' sh tools/run.sh test
    step 'sdk tests' in_dir sdk cargo test --offline --locked
    for crate in air-addon-ui air-journal air-offsets air-package air-sensors air-ui device-assets mqtt-profile; do
        step "$crate tests" cargo test --offline --locked --manifest-path "crates/$crate/Cargo.toml"
    done
}

scripts_group() {
    step 'host scripts' host_scripts
    step 'web check' web_check
}

started=$(date +%s)
group station_group
group panel_group
group shared_group
group scripts_group
wait
if test "${STAND:-}" = 1; then
    step 'stand check' sh panel/scripts/stand.sh check
fi
printf 'Finished in %ss.\n' "$(($(date +%s) - started))"

failed=$(cat "$logs/failed" 2>/dev/null)
if test -n "$failed"; then
    printf '\nFailed:\n%s\n' "$failed"
    exit 1
fi
printf '\nAll checks passed.\n'
