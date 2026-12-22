#!/bin/sh
# Resolve manifests relative to this script. File arguments stay relative to the caller.
set -eu
tools=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)

case "${1:-}" in
    test|fetch)
        action=$1
        shift
        case "${1:-}" in
            '') packages="device-paths forecast-model cgs1-appliance cgs1-diagnostics cgs1-display-tools cgs1-forecast telemetry";;
            device-paths|forecast-model|telemetry) packages=$1; shift;;
            appliance|diagnostics|forecast) packages="cgs1-$1"; shift;;
            display) packages=cgs1-display-tools; shift;;
            *) echo "Unknown package: $1" >&2; exit 2;;
        esac
        if [ "$action" = fetch ]; then
            cargo fetch --locked --manifest-path "$tools/../Cargo.toml"
        else
            for package in $packages; do set -- -p "$package" "$@"; done
            cargo test --offline --locked --manifest-path "$tools/../Cargo.toml" --lib --bins --tests "$@"
        fi
        exit 0;;
    paths)
        shift
        exec cargo run --offline --quiet --locked --manifest-path "$tools/../platform/device-paths/Cargo.toml" --bin paths -- "$@";;
    appliance|appliance-panel|appliance-promote|appliance-upgrade) group=appliance;;
    appliance-history|appliance-logs|appliance-metrics|measure-appliance|measure-scanout) group=telemetry;;
    check-battery|check-compare-live|check-display-return|check-pm25-guard|check-shutdown|compare-live|check-mqtt|check-offline|check-stream|ha-probe) group=diagnostics;;
    assets|compare-screen|preview-resets|compare-arm) group=display;;
    screens)
        # The renderer is the panel's Mac preview, so it builds in panel.
        shift
        cd "$tools/../panel"
        exec sh scripts/preview-mac.sh --tour "$@";;
    weather|serve-device|check-forecast) group=forecast;;
    *) echo 'Usage: sh tools/run.sh COMMAND [arguments] (see tools/README.md)' >&2; exit 2;;
esac
exec cargo run --offline --quiet --locked --manifest-path "$tools/$group/Cargo.toml" -- "$@"
