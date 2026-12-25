# Networking and supervision of air-service on the CGS1

In [standalone mode](APPLIANCE.md), the default service path is `/data/.local-air/appliance/air-service`. For installations updated over Wi-Fi, [check the installed names](STATION.md#reading-from-the-mac). The local HTTP server listens on 127.0.0.1:18787, and the parent process manages WLAN. Wi-Fi status can be queried without stopping the display or sensors.

```sh
adb -d shell '/data/.local-air/appliance/air-service --wifi-status'
adb -d shell '/data/.local-air/appliance/air-service --device-history'
```

Diagnostics return five flags. `up` means the interface is up, `supplicant` means a wpa_supplicant process is present, `associated` means the connection has completed, `ipv4` means an address is assigned, and `dhcp` means a udhcpc process is running on wlan0. Addresses, the network name, and the password are not included in the output. Internet and broker reachability are assessed separately.

### No connections to the manufacturer

With Local Air running and the old dashboard removed, the process list holds only the Linux base services, wpa_supplicant, udhcpc, the launcher, the supervisor, the collector and the panel. SnowApp, its watchdog, MiIO and Node.js are absent. The original SnowApp contains ClearGrass, Qingping and Xiaomi domain strings. Local Air programs and startup files contain none.

A 10-minute `tcpdump` of outbound `wlan0` traffic captured only packets to the local MQTT broker and ARP replies: no DNS, NTP or external addresses. The only listening ports are the local API on 127.0.0.1:18787, the web panel on the device address and `adbd`. Time sync and weather requests run less often and need a longer window. A gateway log from power-on is still needed to prove the absence of vendor traffic over the whole period.

### Broker restart

When the broker restarts, `mqtt` in `/health` goes `connected` → `connection_lost` → `tcp_refused` → `connected` within about 8 s, without restarting the collector. Home Assistant marks the entities `unavailable` and receives fresh values right after the reconnect. A changed login in the profile is picked up without a restart.

## Dedicated launch

Use only when the sensors are free, without SnowApp and the stock watchdog, after [storage preparation](STATION.md). The commands below show launch options on the device itself. They do not install a boot script.

```sh
/data/.local-air/appliance/air-service --supervise
# Example for a trusted local network with your own broker
/data/.local-air/appliance/air-service --supervise --mqtt-host 192.168.1.20 --mqtt-port 1883 --mqtt-id office
```

The [parent process](../src/supervisor/mod.rs) holds a separate `supervisor.lock` lock. It starts `--station` and waits up to 50 s for the first completed cycle, then up to 10 s for each subsequent one. On a hang, it terminates only its own child, waits for it to exit, and rechecks the UART owners. After the child process exits, the delay grows from 1 to 30 s. After two minutes of stable operation, the backoff resets. The device is not rebooted. Reinitializing the sensors may trigger TVOC warm-up. To return to SnowApp during testing, a [separate time-limited script](RECORDING.md) is used.

The [network](../src/supervisor/wifi.rs) is checked every 5 s in another thread. After two identical checks, the service may bring up wlan0, start wpa_supplicant with the existing `/data/etc/wifi/wpa_supplicant.conf`, issue a reconnect command, or obtain an address. If the connection to the same access point was lost, the service renews the lease even if IPv4 is retained. When switching profiles with a leftover address or rolling back after a failed switch, it first releases the old lease and then requests a new one. The service sends signals only to a single confirmed udhcpc process for wlan0. If this is ambiguous or the address is static, the service does not reset the address. After a command, the service continues monitoring every 5 s. An additional 20 s pause applies to command retries, except for bringing up the interface and releasing the lease. If SnowApp, the stock watchdog, or other stock scripts are detected, the service only observes and sends no commands. Network management resumes after one minute, 12 consecutive checks, without stock processes. A short stock script therefore does not disable network maintenance until reboot. The profile is not rewritten. Clock synchronization remains a separate task.

After starting wpa_supplicant or issuing `RECONNECT`, the service can request IPv4 immediately after two confirmations of association with the access point. In the [test with virtual intervals](../src/supervisor/wifi/tests.rs), confirmations arrive at the 5th and 10th seconds. The service requests an address at the 10th second. A repeat request without a response is allowed only 30 s after the first. Monitoring continues while waiting for a response. When working with the DHCP handler, the service marks the previous lease as invalid for time synchronization as soon as it detects a disconnect or IPv4 loss. If the panel has meanwhile completed a network change and confirmed a new address, the repeat request to the previous profile is canceled. A complete outage between two checks may go unnoticed.

## Changing the network from the display

The installed bundle supports scanning. Network switching is implemented in the source code and tested on a Mac with simulated wpa_supplicant and DHCP. The network profile has not been changed on the CGS1.

1. In a new standalone session, the service creates `wifi.lock` in a private temporary directory. Without this file, the [panel](../../services/wifi/src/station.rs) offers only scanning. During connection, the service defers DHCP maintenance and panel replacement. Sensor polling continues independently.
2. When a network is selected, the panel verifies the connection ID and IPv4 acquisition. Only then does it save the network to `/data/etc/wifi/wpa_supplicant.conf`, as the stock firmware does. Unlike the stock firmware, which leaves only the selected network enabled, every saved network stays enabled, so wpa_supplicant joins whichever one is in range, for example after the device moves to another building. The selected network gets `priority=1` and is preferred when several are in range. Blocks the panel cannot use get `disabled=1`. The name of the selected network is written to `/data/etc/wifi/wifi.conf`. After the commit, the panel also enables the other saved networks in wpa_supplicant memory, with keys taken from the configuration, so the fallback works without a reboot. A configuration written by an earlier version keeps the other networks disabled until the next selection. The panel treats networks from the stock firmware as saved: they can be connected to without a password and can be forgotten. Blocks the panel does not support, such as WEP and EAP, are carried over unchanged. The file contains access keys and gets 0600 permissions after writing. It must not be included in reports or public repositories. `SAVE_CONFIG` is not used, since it would write an unverified in-memory entry to the file.
   After syncing the temporary file, [storage](../../services/wifi/src/store.rs) checks for cancellation once more before replacing the configuration. Canceling before this check preserves the previous profile. After replacement, exiting the menu does not undo the completed connection. Cancellation between sync and replacement was tested on a Mac while observing commands to the test radio module.
3. On an error before saving, the panel removes the trial entry and requests a reconnect. If the address has already changed, the service requests a renewal once the connection is restored. Recovery depends on access point availability.
4. After an interrupted operation, `wifi.pending` indicates that reconciliation is needed. The panel removes only entries tagged by the app and keeps the connection for networks that wpa_supplicant loaded from the configuration. A normal panel replacement does not require selecting the network again.
5. "Forget" removes the network block from the configuration and all its entries from wpa_supplicant memory, including those loaded from the file.

Profiles from previous panels in `/data/.local-air/wifi.json` are migrated into the configuration under `wifi.lock` on first launch. The last of them becomes the selected network, and then `wifi.json` is deleted.

At startup of the `upgrade-03` bundle, the [recovery script](../scripts/appliance/appliance-wifi.sh) uses the same `wifi.lock` via BusyBox flock. If the lock is held, it retries later. While `wifi.pending` exists, it does not enable the profile. If `wifi.active` exists or `wifi.json` is non-empty or corrupted, the choice is left to the panel. If the file is absent or after the last network is removed (`[]`), a one-time in-memory launch of the saved stock network is possible. Test `sh ../tools/run.sh test appliance wifi` now checks 23 scenarios in each of the two interpreters on a Mac. On the CGS1 itself, a temporary lock, empty, missing, and non-empty profiles, and an incomplete connection were tested with a mock Wi-Fi client in tmpfs. The network was not switched.

On a cold start, wpa_supplicant itself connects to networks from the configuration, and the panel registers nothing and writes an empty `wifi.attempted`. A `wifi.dhcp` file with the value `renew` means the lease still needs to be checked. A profile number in this file confirms address acquisition during a manual switch.

In the new local build, after a successful wpa_supplicant restart, the [service](../src/supervisor/wifi.rs) resets the old binding of network ID to address and time server under the shared lock. Even if the ID matches, the active DHCP client must renew the lease. A static IPv4 address is preserved. A previous attempt with an active local profile is marked with the word `local` in `wifi.attempted`. Only in this case does the service remove the marker. The [panel](../../services/wifi/src/station.rs) sees that no marked entries remain, clears `wifi.active`, and leaves network selection to wpa_supplicant, which has reread the configuration. After a regular panel replacement, the marker stays in place.

For the stock profile, the service uses the same script as at boot. It looks up the ID again by exact name match and checks for an `OK` response from the client. On failure, up to 12 checks are available. A busy lock, an unavailable service, and an unfinished panel operation do not consume an attempt. The active connection is not switched. The stock configuration file stays unchanged.

After the "Forget" command for the active network, an empty marker keeps the panel's retry from selecting another saved network in this session. wpa_supplicant itself can still join another enabled saved network. For recovery after a failure, `wifi.pending` stores the operation type, and for deletion also the expected number of remaining entries. The panel uses the list size to determine whether the file replacement finished. This marker contains no network names or passwords. On a Mac, both interruption points, a restart with a new network ID, and a client rejection with a `FAIL` response on successful process exit were tested. These changes are not yet installed on the device.

Mac checks run from `station` with `cargo test --release --locked --offline supervisor` and with `cargo test --release --locked --offline -p air-wifi`. On the device, the A → B → A transitions, IP and DNS checks, turning off the test access point, and history retention while offline still need separate testing.

### Operations and owners

The [contract](../../services/wifi/src/contract.rs) starts one operation at a time. It refuses a second one until the first has reported its result, and refuses what the session cannot do: without `wifi.lock` only scanning is available. Every accepted operation ends in one result. "Lock" is the shared `wifi.lock`, for which an operation waits up to 10 s.

| Operation | Runs in | Lock | Commit point | Result | Time limit |
| --- | --- | --- | --- | --- | --- |
| Link status | Panel | No | None, reads only | Association, address, signal | Reply from the control socket |
| Scan | Panel | Only to finish an interrupted operation | None | Network list | 12 s |
| Connect, use saved | Supervisor | Whole operation | Rename of `wpa_supplicant.conf` after the address is confirmed | Connected | 22 s to associate, up to 3 s to release the old address, 12 s for the new one |
| Forget | Supervisor | Whole operation | Rename of `wpa_supplicant.conf` | Forgotten | Replies from the control socket |
| Reconnect | Supervisor | Only for the decision | None, the profile is unchanged | Connected | 16 s |
| Recovery when a panel starts | Supervisor | Each attempt | Moving `wifi.json` into the configuration | None, `wifi.attempted` is written | 60 s |
| Settings reset | Panel | Whole file commit, without waiting | `.reset-v1` | Restart of the panel | None |
| Radio start, lease, boot restore | Supervisor | Each 5 s check | None, the state is in memory | Journal entry | 20 s between attempts |

For connect, forget, reconnect and recovery, the panel sends a request to the [service](../../services/wifi/src/service.rs) through `wifi.sock` in the private session directory. Both programs use the same driver, lock and markers. In a session of an older supervisor there is no socket, and the panel runs the operation itself. It also does so when the supervisor refuses a request it does not know.

The panel stops waiting for scan, connect and forget after 55 s and shows a timeout. The worker still finishes its rollback, and its late result is dropped.

A failure is one of: wrong password, timeout, unavailable, unsupported security, failed connection, or failed removal. Cancellation is a request. Before the commit point it restores the previous network and reports "unavailable". After it, the operation completes. A client that goes away cancels its operation, so when the panel process dies, the supervisor returns to the previous network. If the process that runs the operation dies, `wifi.pending` makes the next panel reconcile the radio with the configuration on disk.

The configuration file is the authority for saved networks, and `STATUS` together with `clock.lease` is the authority for the current connection. The handoff to a supervisor service keeps the lock, the marker and both of these.

The [supervisor](../src/supervisor/wifi/network.rs) looks at wlan0 every five seconds under `wifi.lock` and writes the state, profile number, network name and address to `wifi.status` in the private session directory. The status icon and the network list use this report for up to eight seconds while it shows a working connection. Otherwise the panel asks `STATUS` itself. Taking `wifi.lock` removes the report. A lost connection can therefore show up to one report later than with a direct query.

### Recovery from "Private Cloud"

In the original `ThirdMqttPage.qml`, the second row calls `reconnectNetworkWithCache()`. In the standalone panel, when Wi-Fi is available, tapping refreshes the MQTT status via the local `/health`. When the connection is lost or there is no IPv4 address, a "Restore Wi-Fi" action appears. Navigating to the page and the label changing during a tap do not trigger anything by themselves.

The [panel driver](../../services/wifi/src/station/reconnect.rs) rereads `STATUS` under `wifi.lock`. For the `DISCONNECTED` and `INACTIVE` states, it verifies that startup has finished and that no operations are pending. It requires that every enabled entry be a saved network, and in a local session that the local profile be enabled through its own entry. After "Forget", with an enabled network that is not saved, or with an unclear response, the panel does not send the command. If a second check still shows a disconnect, the panel requests `RECONNECT` once. Profiles, passwords, and network selection stay the same.

Waiting for the connection happens outside the lock. Each attempt gets 16 seconds. DHCP stays with the service. Confirming Wi-Fi requires `COMPLETED` and a usable IPv4 address. If the DHCP handler left an empty `clock.lease`, the panel waits for network setup to finish. The previous access point's address in the `STATUS` response does not by itself confirm the connection. For a static address and the previous service version without a lease marker, the earlier checks are sufficient. If the address is not confirmed within 16 seconds, the service continues recovery in the background. The broker status is refreshed independently. Leaving the page cancels the wait. On a Mac, local socket responses, address acquisition, cancellation, rejection, and a repeated tap were tested. Losing and restoring the access point on an isolated network still needs testing on the device.

### DHCP completion and clock synchronization

When restoring a saved profile, the panel requests a lease renewal even with a static IPv4 address. In this case, the service clears the `renew` request after two consecutive checks, 5 seconds apart, show a connection to the same profile. Time sync is allowed again, and the address stays the same. An unfinished network selection aborts the check. If the DHCP client exited but its address remains on the interface, the service keeps waiting for lease confirmation or for the address to disappear.

When DHCP starts with the [station handler](../src/supervisor/wifi.rs), a renewal request creates an empty `clock.lease` in the private session directory. It pauses automatic time sync. The DHCP client receiving the signal does not yet mean that routes and DNS are updated. After the stock script finishes successfully for `bound` or `renew`, the handler writes option 42 data, if present, and atomically publishes a non-empty lease marker. A stock script failure or address removal leaves the marker empty. Without the handler, and for a static address, no marker is required.

In `clock.dhcp`, the device's IPv4 address comes first, followed by space-separated private time server addresses from option 42. The first 15 unique addresses are kept in their original order. A file with a single server remains compatible. A repeated response without option 42 removes the old list. Before using the file, the collector checks the client address assignment, the list contents, and that the lease marker is unchanged.

When `cksum` is available, a regular renewal with the same parameters keeps the previous marker. On a connection drop or profile change, it changes, even if the router and DNS have the same addresses on both networks. [DHCP simulation tests](../src/supervisor/wifi/tests.rs) cover both response orders, missing option 42, a connection drop, and a stock script failure. [Time sync rules](STATION.md#automatic-time-sync) apply only when automatic configuration is enabled.

If the device still has an IPv4 address after Wi-Fi returns but the lease marker is still empty, the service requests renewal again. To do this, it must see the same profile and a single DHCP process on `wlan0` with the current session's handler twice in a row. The checks are 5 seconds apart, and after the request the service waits an additional 20 seconds. Before retrying, it checks the client and the marker once more. A late confirmation cancels the retry. The service does not release the address or erase the confirmation. With several clients, it waits until only one remains.

The [offline recording test](../src/live/clock/recovery.rs) on a Mac simulates 12 hours without a network plus another 12 hours after a restart with the same DNS and an unconfirmed lease. With a reliable hardware clock, over 43,200 polls SQLite stores 96 quarter-hour points each for CO₂, temperature, humidity, and TVOC. For the disabled PM2.5, all intervals are empty. After the lease is confirmed, automatic sync moves to the `checking` state. The test uses a virtual clock and readings, without network access.

## MQTT profile

[On-display settings](../../panel/README.md#local-mqtt) save `/data/.local-air/mqtt.json` in a private directory with 0700 permissions. The file is written with 0600 permissions via a temporary file, sync, and atomic rename. The password is stored on the device in plain text. Do not include this file in public exports. `/health` contains no address, login, or password.

If a temporary name with the same PID remains after a power failure, the editor creates a different private file. Before renaming, it compares the original profile with the disk. Until the rename happens, the previous parameters stay in effect. After it, the service sees the new version even if the directory sync fails. The panel keeps the warning for this version when the editor is reopened. Tapping the checkmark without new edits repeats the profile check and directory sync, keeping the version number and the publisher's open file.

In `mqtt_source=profile` mode, the `mqtt_profile_pending` field in the [/health response](../src/server/physical/mod.rs) is `true` until the first settings check and while waiting for the HTTP port number if the broker uses the same IP. After the check, `mqtt_profile_error=true` indicates an error. If both flags are cleared and `mqtt=null`, publishing is disabled. Even with settings version zero, a first start without a file can be told apart from a corrupted file. The panel understands older responses without the pending field. To confirm a save, it waits for an explicit `mqtt_profile_error=false`, the applied version, and a valid publisher state.

During a normal station start and in a development session, the [watcher](../src/server/physical/mqtt_settings/mod.rs) checks the profile every two seconds. On replacement, it stops the previous publisher before starting the new one. If the file is missing, publishing is disabled, or the profile is invalid, the publisher does not run. All time-limited sessions, including the boot probe before SnowApp, and trace recording do not read the profile. For a standalone time-limited station, explicit broker selection via launch arguments remains available. Explicit `--mqtt-port` arguments with command-line parameters take precedence. The simulator runs separately.

Between a save and the next profile check, the old connection may stay open. Before connecting and after taking a snapshot for each message batch, the [publisher](../src/mqtt/mod.rs) checks that the same [settings file](../../services/mqtt-profile/src/lib.rs) is still at the profile path. Metadata is sufficient for this check. If the file is replaced or deleted, the service rejects new automatic and manual sends over the old connection, removes the send button, and ends the session. In local-air format, `offline` is sent before disconnecting. Messages already queued before the replacement may still reach the previous broker.

The `mqtt_source` field in `/health` takes `profile`, `cli`, or `unavailable`. The `mqtt_revision` field lets you verify that a saved version was applied, and `mqtt_profile_error` reports a read or apply failure. When the publisher is inactive, `mqtt` is `null`. When it is active, this object contains `id`, `port`, `connected`, and `ha_discovery`. For [Qingping mode](MQTT.md#qingping-format), `"format":"qingping"` is also sent, and `ha_discovery` is always off. Actual delivery to a home broker needs separate testing. The local `cargo test --release --locked --offline --bin air-service loopback` test covers CO₂ publishing, a port change, and stopping when sending is disabled, on two temporary TCP sockets.

## Data

`--station` and `--supervise` serve GET on `127.0.0.1:8787`. The port is changed with `--port`. The `--http-bind` option accepts a specific private IPv4 address or loopback. If the address is unavailable, the persistent service retries after 10 s and keeps polling. In a limited test run, a port bind failure returns control immediately. Three persistent threads serve requests. Each connection gets up to 750 ms, but the first request byte must arrive within 200 ms. As a result, idle network connections do not delay `/v1/state` for the display. HTTP has no authentication, and MQTT has no TLS. Keep HTTP on loopback if the local network cannot be trusted.

| Path | Data |
|---|---|
| `/v1/state` | `simulated=false`, `source=direct`, device time in Unix ms, latest snapshot, and channel statuses |
| `/v1/settings` | Polling period and whether PM2.5 is enabled |
| `/v1/history/24h` and `/v1/history/30d` | Local SQLite windows, gaps represented as `null` |
| `/health` | Poll count, sensor status, wlan0 link flag, and MQTT status |

While a channel is warming up, temporarily faulty, or polling has stopped for 6 s, numeric values are hidden. Other ready channels are published independently. Besides the profile, MQTT can be enabled via `--mqtt-port`. The default address is `127.0.0.1`, and a private IPv4 address is also allowed via `--mqtt-host`.

`--mqtt-auth` requires a regular file of up to 4096 bytes with 0600 permissions, with the username and password on separate lines. Point to the file itself, not a symlink. The service rejects files that have additional hard links. Command-line options are not saved to SQLite. Use a dedicated account with access only to the required topics. The password is sent over the network in plain text.

For `--mqtt-id office`, the topic root is `local-air/device/local_air_office`. The device publishes `availability`, `<channel>/availability`, and `<channel>/state`. The default suffix is `cgs1`. The `sim_` prefix is reserved. Readings are published without retain and statuses with retain. After the connection is restored, the current snapshot is sent. History stays on the device. The optional `--ha-discovery` adds six `homeassistant/sensor/local_air_office/<channel>/config` announcements and a subscription to `homeassistant/status`. Learn more about the [MQTT format](MQTT.md).

## Live MQTT over USB

The check requires a running air-service with direct polling, a trustworthy clock, four ready channels, and PM2.5 turned off. Docker on the Mac must have local `eclipse-mosquitto:2` and `ghcr.io/home-assistant/home-assistant:2026.12.2` images. You can specify a different HA version with `--ha-image`. From the `station` directory, run

```sh
sh scripts/arm-cargo.sh build --release --offline --locked --example mqtt-usb
sh ../tools/run.sh check-stream --observe
```

The [check](../../tools/diagnostics/src/mqtt/stream.rs) launches a separate [ARM process](../examples/mqtt_usb/observe.rs) in `/tmp` on the CGS1. It fetches snapshots from `127.0.0.1:18787/v1/state` and uses the stock Rust publisher with the `local_air_lab` ID. Its local socket is bridged over USB to a temporary Mosquitto. The Mosquitto and HA containers share an isolated network stack with no LAN access. The display, collector, sensors, and saved MQTT profile keep running. The test exits automatically and removes the temporary files and port forwarding.

Home Assistant discovers one device with six entities. The check verified the BH1721 reading in lux in Home Assistant and the matching MQTT messages. It compares timestamps, units and values for several samples on each active air channel, the absence of PM2.5 publications while it is `unavailable`, rediscovery after `homeassistant/status online`, and `offline` when the publisher stops. Production profiles are not changed.

`auth_rejected` is the broker's response during connection setup. The CGS1 log cannot distinguish invalid credentials from denied access: check the broker's log.

## Stream replay

In `stream` mode, the device sends sensor data over USB to a Mosquitto broker in Docker with `--network none`. The first run delivered 180 records with no errors, all time/value pairs matched the diagnostic SQLite, and isolated Home Assistant showed one device with four values and PM2.5 `unavailable`. `--station` and `--supervise` refuse to run against a busy UART while SnowApp is running.

The run artifacts are in `recordings/20261215-153128.6bKsb1/`. The directory is local. Verifying the records and replaying in isolated HA with already pulled images work without the device.

```sh
sh ../tools/run.sh check-stream --replay recordings/20261215-153128.6bKsb1
```

The USB bridge check without stopping SnowApp is run from the station directory.

```sh
sh scripts/arm-cargo.sh build --release --offline --locked
sh scripts/arm-cargo.sh build --release --offline --locked --example mqtt-usb
sh ../tools/run.sh check-stream
```

**The `--live` option of the [tool](../../tools/diagnostics/src/mqtt/stream.rs) temporarily interrupts the display and stock transmission.** It starts [protected polling](../scripts/dev/co2-trial.sh) after checking the connection to the broker. After SnowApp returns, TVOC warms up again.

Failure and hang scenarios were tested on test processes. Profile switching and DHCP recovery logic were verified with tests. Actual network switching, long-running `--supervise` after a cold start, and the connection to the home broker have not been tested yet.
