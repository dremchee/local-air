# CGS1 script checks

## When a recording can be deleted from the device

[Observation](../station/scripts/device/observe-device.sh) and [recording](../station/scripts/dev/run-co2-trial.sh) leave the session path in `device-path`. On a USB error, check this directory and the local log first. A file ending in `.raw` may contain only the beginning of the output. A repeated run creates a different session.

Before running, the [shared script](../tools/adb.sh) verifies the SHA-256 of the uploaded files. After copying the database, it compares it with the original on the device. The check is designed for a trusted CGS1 and detects transfer errors. It does not establish the device's authenticity.

| Scenario | What else is required to delete the database |
| --- | --- |
| Observation | Successful ADB exit, last line `AIR_LIVE_OK`, successful `quick_check` and summary query |
| Recording, stream, panel | `integrity_check`, one completed recording of the required duration, ready readings for four channels, a `PASS` mark for the required mode, and a final `status=0` |

## Run costs

| Operation | Before | After |
| --- | --- | --- |
| Uploading and verifying input files for the [ARM preview](../panel/scripts/check-arm.sh) | 4–10 ADB calls | 2 ADB calls |
| Uploading and verifying three files for the [development session](../station/scripts/dev/dev.sh) | 4 ADB calls | 2 ADB calls |
| SQLite checks and summary in `record` mode | 4 SQLite runs | 2 SQLite runs |
| Building panel examples for the [test rig](../panel/scripts/stand.sh) in `perf` and `calibrate` modes | 2 Cargo runs | 1 Cargo run |

Only the listed operations are counted here. Transfer time depends on USB and the size of the input data.

## How to check without a device

From the project root, run `make check`. The `host scripts` stage checks shell script syntax and runs two test suites. They require `shasum` and `sqlite3`.

- [USB transfer](../tools/tests/adb.sh) checks session paths, a disconnect after the success signal, an incorrect checksum, and preservation of the original database on errors.
- [Background processes](../tools/tests/processes.sh) checks termination of the simulator and the measurement on error, cleanup of temporary SQLite files, and stopping the test rig after a failed build.

The tests substitute ADB, Docker, and test programs. A separate [QML check](../station/docs/SIMULATION.md) uses the real simulator.
