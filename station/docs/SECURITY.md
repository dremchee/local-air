# Station security review, December 18, 2026

We reviewed MQTT credential reading, profile switching, and history processing in the local HTTP API. The network mode and response format are unchanged. In device mode, [HTTP is available only on loopback](../src/server/physical/mod.rs#L276). A standalone run with local network access is subject to [restrictions and configuration recommendations](NETWORK.md).

## Protecting the password file

Previously, the service checked the path from `--mqtt-auth` and then reopened it for reading. If the file was replaced between these operations, the permission and size checks applied to the previous file. The risk arises when someone has local write access to the directory.

Now [credentials](../src/server/physical/mod.rs#L50) opens the file once and validates it through the descriptor. The service rejects a symbolic link in the last path component, additional hard links, and group or other-user access. Reads are limited to 4096 bytes plus one sentinel byte. If the size read differs from the validated size, startup with this file is aborted. Store the file in a directory controlled by the administrator.

The [credentials file test](../src/server/physical/mqtt_settings/tests.rs#L32) checks permissions, links, line count, CRLF line endings, and the boundary between 4096 and 4097 bytes.

## Replacing the MQTT profile

When `mqtt.json` was atomically replaced with identical contents, the monitor could leave the publisher bound to the old file. The publisher itself exited when it detected the replacement, so publishing could stop until the next poll.

Now the [monitor](../src/server/physical/mqtt_settings/mod.rs#L117) checks both the setting values and [whether the open file is current](../src/mqtt/mod.rs#L99). On replacement, it waits for the previous thread to stop and starts a new one in the same pass. The [test](../src/server/physical/mqtt_settings/tests.rs#L67) distinguishes a routine repeated poll, an overwrite with the same data, a password change, and disabling the profile.

## Memory and computation when reading history

The [aggregator](../src/history/mod.rs#L132) fills seven series of 96 quarter-hours or 30 daily ranges in a single pass over SQLite. Previously, it accumulated all query rows in memory and iterated over them separately for each series. The PMV and POA indices are still computed before user corrections are applied.

In the [full-month test](../src/history/tests.rs#L5) on 2880 rows with populated channels, the number of calls to the day-resolution function dropped from 20,167 to 2881. That is one call per row plus one for the current day. The [archive tests](../src/history/archive/tests.rs#L339) cover local midnight and short and long days. Response time and memory usage on a physical CGS1 were not measured.

You can rerun the checks with `cargo test --offline --locked` from the `station` directory or `make check` from the project root.
