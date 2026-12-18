# CGS1 utility review

We reviewed the USB installer, package build, history reconciliation, Home Assistant diagnostics, and forecast cache. The main changes concern selecting the file for rollback and making the manifest match the verified images. The review covers the source code and local tests with simulated USB. Install and rollback commands were not run on a physical device.

## Medium priority

### 1. Reading the Backup During rollback

The installer read `start.sh` before checking the directories, then checked the file and passed its path to ADB again. If the path changed between these operations, a different file could end up in the transfer. The device already verified the checksum before installation.

The installer now selects the [expected checksum based on the SnowApp version](appliance/src/usb.rs#L17). The [backup check](appliance/src/usb.rs#L94) opens the device directory and the file relative to the already verified directories. They must be owned by the user who ran the utility, with no group or other access. Symlinks and extra hard links to the file are rejected. The read limit for the startup script is 1 MiB.

[During rollback](appliance/src/usb.rs#L427), the installer writes the verified bytes to a separate temporary directory with 0700 permissions and passes that copy. Verification on the device is preserved. [Tests](appliance/src/usb.rs#L566) check size, permissions, links, and repeated saving.

### 2. Package Consistency

Previously, ARM files were reopened for each check and for populating the manifest. If a rebuild happened between reads, the checksum could belong to a different version of the file.

The [pair check](appliance/src/bundle.rs#L82) now determines compatibility and computes SHA-256 over the same bytes. The [generator](appliance/src/bundle.rs#L153) writes these checksums to the manifest. The contents of the original launch script also come from the verified buffer. The [test](appliance/src/tests/mod.rs#L145) replaces one image after the check and compares the manifest against the original version. If the images change, the package must be rebuilt.

## Low priority

### 3. Size and Contents of Diagnostic data

The [ADB handler](appliance/src/lib.rs#L99) in the `appliance` package limits the text response to 2 MiB. This includes calls from `telemetry`. The temporary file is checked while polling the process and can briefly exceed the limit. When reading into memory, the utility checks one extra byte beyond the limit. The limit does not apply to the files themselves transferred via `push` and `pull`.

The [ha-probe](diagnostics/src/mqtt/ha.rs#L40) command accepts up to 64 KiB from standard input. With an unexpected set of channels, the [diagnostics](diagnostics/src/mqtt/mod.rs#L40) no longer print the contents of the input object. We tested [the size boundary and the absence of input values in the error](diagnostics/src/mqtt/ha.rs#L155).

### 4. Duplicate Timestamps

When comparing snapshots, the last entry could hide a previous one with the same timestamp. [History reconciliation](telemetry/src/history/receipt.rs#L440) rejects duplicates in measurements and in the compared display corrections. The [test](telemetry/src/history/tests.rs#L647) checks both snapshots.

## Resource usage

* When preparing the manifest, each ARM image is read once. The separate [file SHA-256 check](appliance/src/lib.rs#L174) works in streaming mode.
* When writing the [snapshot](telemetry/src/history.rs#L362) and [ISO export](telemetry/src/history/archive.rs#L122), the array of points is moved into the final JSON without a full copy. Writes are buffered with a completion check.
* The [forecast proxy](forecast/src/relay.rs#L118) shares the finished response between the cache and the handlers. The [test](forecast/src/relay.rs#L262) checks that the response and the cache use the same buffer.

Rerun the checks from the project root with `make tools-check` and `make check`. Runtime and peak memory usage were not measured on a Mac.
