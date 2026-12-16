#!/bin/sh
# Resolve manifests relative to this script. File arguments stay relative to the caller.
set -eu
tools=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)

case "${1:-}" in
    check_panel) shift; set -- check-forecast "$@";;
    serve_device) shift; set -- serve-device "$@";;
    appliance_logs) shift; set -- appliance-logs "$@";;
    appliance_metrics) shift; set -- appliance-metrics "$@";;
esac

case "${1:-}" in
    test|fetch)
        action=$1
        shift
        case "${1:-}" in
            '') manifests="../crates/device-paths ../crates/forecast-model .";;
            device-paths|forecast-model) manifests="../crates/$1"; shift;;
            appliance|diagnostics|display|forecast|telemetry) manifests=$1; shift;;
            *) echo "Unknown package: $1" >&2; exit 2;;
        esac
        for dir in $manifests; do
            if [ "$action" = fetch ]; then
                cargo fetch --locked --manifest-path "$tools/$dir/Cargo.toml"
            else
                cargo test --offline --locked --manifest-path "$tools/$dir/Cargo.toml" "$@"
            fi
        done
        exit 0;;
    paths)
        shift
        exec cargo run --offline --quiet --locked --manifest-path "$tools/../crates/device-paths/Cargo.toml" --bin paths -- "$@";;
    appliance|appliance-panel|appliance-promote|appliance-upgrade) group=appliance;;
    appliance-history|appliance-logs|appliance-metrics|measure-appliance|measure-scanout|boot-check|boot-trial) group=telemetry;;
    check-battery|check-compare-live|check-display-return|check-pm25-guard|check-shutdown|compare-live|check-mqtt|check-offline|check-stream|ha-probe) group=diagnostics;;
    assets|compare-screen|check-panel|preview-resets|compare-arm) group=display;;
    weather|serve-device|check-forecast) group=forecast;;
    *) echo 'Usage: sh tools/run.sh COMMAND [arguments] (see tools/README.md)' >&2; exit 2;;
esac
exec cargo run --offline --quiet --locked --manifest-path "$tools/$group/Cargo.toml" -- "$@"
