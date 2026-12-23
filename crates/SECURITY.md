# CGS1 shared libraries

We reviewed five libraries used by the panel, the service, and the Mac utilities. The biggest risk when configuring the build was overlap between working directories and update directories. In MQTT, the active profile check now accounts for directory permissions. Data formats and network protocols are unchanged.

## Medium priority

### 1. Paths and build compatibility

With `updates = "."`, the update directory is the same as the install root. Previously, `bin`, `config`, or `data` could be given the name of one of the directories managed by the installer. [Parsing device.toml](../platform/device-paths/layout.rs#L71) now reserves the names `panel-b`, `pair-b`, `pending-panel`, and `pending-pair` in this layout. With a separate update directory, matching names in different directories are allowed.

[Image verification](../platform/device-paths/src/lib.rs#L28) rejects an incompatible or incomplete path label even if the image also contains a correct label. Older images without labels still pass this check to allow rollback. [Directory conflicts and mixed labels](../platform/device-paths/tests/layout.rs#L89) were tested. [Path substitution](../platform/device-paths/src/lib.rs#L9) now traverses the source template once.

### 2. MQTT active profile directory

Previously, the sender checked only the file, and a change to directory permissions was detected only on the next profile load. [ProfileFile::current](../services/mqtt-profile/src/lib.rs#L93) now also verifies the directory's owner, restrictive permissions, and identity. This adds one metadata query per profile check. [Tests](../services/mqtt-profile/tests/profile.rs#L292) cover broadened permissions and replacement of the directory with a symlink to the original directory.

## Low priority

### 3. Closing the local socket

When a request completes or the sender disconnects, [path cleanup](../services/mqtt-profile/src/report.rs#L55) checks the file type, device number, and inode. [A test](../services/mqtt-profile/src/report.rs#L164) confirms that a new socket that has already taken over the old path is left intact. The check and the removal remain separate operations, so the communication directory must stay closed to other users.

### 4. Settings size and version

[The correction profile](../core/air-offsets/src/profile.rs#L51) and [the time server list](../core/air-offsets/src/time.rs#L65) use the same 16 KiB limit when parsing snapshots as the service uses when reading them. If time settings are missing or invalid, a valid empty version 1 profile is returned. The default list still means using DHCP and the stock servers. [Corrections](../core/air-offsets/src/profile.rs#L104) and [time settings](../core/air-offsets/src/time.rs#L79) were tested at the limit boundary.

### 5. Forecast time

[The hour index](forecast-model/src/lib.rs#L48) checks for overflow on subtraction. [The summary](forecast-model/src/lib.rs#L106) limits the search for the start of the day to the available hours and collects extremes and icons in a single pass. If AQI data is missing for even one hour, both daily AQI values remain empty. In [the test covering 15 full UTC days](forecast-model/src/lib.rs#L218), the number of UTC-to-local time conversions dropped from 738 to 363. Edge timestamps and stopping the search when the date does not change were tested separately.

### 6. Resource loading

[SnowApp loading](../platform/device-assets/src/lib.rs#L168) is capped at the size of the two supported files, 4,925,568 bytes. SHA-256 verification over the bytes read is retained. When adding another version, check both the size and the checksum.

[Qt resource traversal](../platform/device-assets/src/lib.rs#L76) skips unneeded branches and passes the decompressed buffer without an extra copy. Compared with the previous code on both local versions, the number of visited nodes dropped from 521 to 175. All 87 resources in each pair matched byte for byte.

## Checks

From the project root, `make check-all` runs the tests, ARM target checks and web code checks. To check the panel with a local backup of the system font, run `cargo test --locked --offline --features device-assets --lib load_device_font_from_local_backup` from `panel`. If the original copy is missing, this test skips the comparison. Operation counts were collected locally. Startup time and memory usage on a physical device were not measured.
