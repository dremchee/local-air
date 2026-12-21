#!/bin/sh
# Run every offline check before a commit. Needs no CGS1 and no network.
# STAND=1 also runs the Docker stand check. Every step runs, failures are listed at the end.
set -u
root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"

failed=
step() {
    name=$1
    shift
    printf '\n==> %s\n' "$name"
    start=$(date +%s)
    if "$@"; then
        printf '<== %s ok (%ss)\n' "$name" "$(($(date +%s) - start))"
    else
        printf '<== %s FAILED\n' "$name"
        failed="$failed
  $name"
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

step 'host scripts' host_scripts
step 'station tests' in_dir station cargo test --offline --locked
step 'panel tests' panel_tests
step 'Mali panel build' in_dir panel sh scripts/arm-cargo.sh build --offline --release --locked --features device-assets --bin air-display --target-dir target
step 'tools and shared crates tests' sh tools/run.sh test
step 'sdk tests' in_dir sdk cargo test --offline --locked
step 'sdk preview tests' in_dir sdk/preview cargo test --offline --locked
step 'sdk preview wasm build' in_dir sdk/preview cargo build --offline --locked --release --target wasm32-unknown-unknown
for crate in air-addon-ui air-offsets air-package air-sensors air-ui device-assets mqtt-profile; do
    step "$crate tests" cargo test --offline --locked --manifest-path "crates/$crate/Cargo.toml"
done
step 'station ARM build' in_dir station sh scripts/arm-cargo.sh check --offline --locked --all-targets
step 'panel ARM build' in_dir panel sh scripts/arm-cargo.sh check --offline --locked --features device-assets --all-targets
step 'web check' web_check
if test "${STAND:-}" = 1; then
    step 'stand check' sh panel/scripts/stand.sh check
fi

if test -n "$failed"; then
    printf '\nFailed:%s\n' "$failed"
    exit 1
fi
printf '\nAll checks passed.\n'
