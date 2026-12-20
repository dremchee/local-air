# Networking and supervision of air-service on the CGS1

In [standalone mode](APPLIANCE.md), the default service path is `/data/.local-air/appliance/air-service`. For installations updated over Wi-Fi, [check the installed names](STATION.md#reading-from-the-mac). The local HTTP server listens on 127.0.0.1:18787, and the parent process manages WLAN. Wi-Fi status can be queried without stopping the display or sensors.

```sh
adb -d shell '/data/.local-air/appliance/air-service --wifi-status'
adb -d shell '/data/.local-air/appliance/air-service --device-history'
```

Diagnostics return five flags. `up` means the interface is up, `supplicant` means a wpa_supplicant process is present, `associated` means the connection has completed, `ipv4` means an address is assigned, and `dhcp` means a udhcpc process is running on wlan0. Addresses, the network name, and the password are not included in the output. Internet and broker reachability are assessed separately.

On December 16, 20 consecutive socket snapshots of the panel, collector, and supervisor processes showed only the local API listening port. Short-lived outbound connections could have occurred between snapshots. Verifying that there are no connections to the manufacturer still requires a gateway log with DNS and IP connections.

### Connections in a standalone session

On December 16, the device was running panel `b7fe18f1`, collector `f3b88f92`, and the saved dashboard. A separate Node.js process was running `climate.js` from `/data/.cgs1-ha`. It serves the dashboard. SnowApp, its watchdog script, and MiIO were absent from the process list. The original copy of SnowApp contains ClearGrass, Qingping, and Xiaomi domain strings. Checking for these strings in the running programs, startup files, and the `7e5a71b2` / `9ec97af4` pair found no matches. Strings alone cannot establish actual network behavior.

Over two minutes, 315 outbound IP packets were observed on `wlan0`. Of these, 241 packets went to TCP 443 at an address from the DNS response for Home Assistant, 33 to local MQTT, 14 to DNS, and 13 to ICMPv6 control traffic. For the remaining 14 TCP 443 packets and two of the 14 DNS queries, the destination was not determined in this interval. The counters reflect packets, including retransmissions, and do not by themselves confirm a successful connection.

Next, over 17 minutes ending at 15:59:41 MSK, 4,296 outbound IP packets were captured with no capture losses. In this check, names were matched to addresses from DNS responses for two services of the saved dashboard. Observation on `wlan0` is limited to the device itself, and only counters were kept in the report.

| Destination | DNS queries | Outbound packets |
|---|---:|---:|
| Address from the Home Assistant response | 94 | 2,015 over TCP 443 |
| Addresses from the exchange-rate response | 2 | 15 over TCP 443 |
| Local network | — | 2,266, including 96 DNS queries |

No other external addresses were found in this window. DNS addresses may be shared by multiple domains. This matching does not establish the sender of each packet and does not retroactively identify the 14 packets from the previous measurement. Connections to ports 1883 and 18088 are visible on the local network. The old forecast profile still uses a weather server. The network, autostart, and settings were not changed during the observation. Gateway verification from power-on and testing without WAN remain separate items.

### Connections after removing the dashboard, December 17

The device was running panel `609f7b76` and collector `7218a129`, and the `/data/.cgs1-ha` dashboard had been removed. At 11:46 the process list contained only init, syslogd, klogd, udevd, adbd, dbus, wpa_supplicant, udhcpc on `wlan0`, the standalone launcher (`launcher`, `appliance-guard.sh`), the supervisor, the collector, and the panel. SnowApp, its watchdog, MiIO, and Node.js were absent. Listening ports: the local API on 127.0.0.1:18787, the `air-display` web panel on the device address, and the `adbd` port. The only established external connection was to the MQTT broker on the local network.

From 11:50:57 to 12:00:58 MSK, `tcpdump` on the device recorded headers of outbound packets from `wlan0`. It captured 968 packets, and the kernel dropped none. Of these, 954 TCP packets went to the local MQTT broker on port 1883, and 14 were ARP replies. There were no DNS or NTP queries and no connections to external addresses, including direct IPs, in this window. Time synchronization and weather requests run less often and did not fall within the window. The counters are saved in `station/recordings/net-20261217/`.

### Broker restart, December 17

Collector `7218a129` published to the home broker on the local network with the identifier `local_air_cgs1`, separate from the old `qingping_cgs1` entities. The revision 4 profile with a login connected at 10:53:57 without restarting the collector, after the broker had rejected the previous profile with the error `auth_rejected`. At the 11:00 boundary, values in Home Assistant matched the API and SQLite ([LIVE](LIVE.md#independent-polling-on-the-cgs1-december-17-2026)).

From 12:15:42 to 12:25:40, `/health` and the device's TCP table were polled about three times per second while the broker was restarted:

| Time | `mqtt` in `/health` | Connection |
|---|---|---|
| before 12:16:33 | `connected` | port 54040, opened at 10:53:57 |
| 12:16:33 | `connection_lost` | closed |
| 12:16:34–12:16:40 | `tcp_refused` | broker not accepting |
| 12:16:41 | `connected` | new port 38963 |

The collector and supervisor processes did not restart. In Home Assistant, the entities became `unavailable` at 12:16:32.9 and received fresh values at 12:16:43.6: CO₂ 694 ppm, PM2.5 9.93, TVOC 715.32. At 12:24 the device was rebooted for trial panel `0b03586b`, and after boot MQTT reconnected and the entities in HA updated.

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

1. In a new standalone session, the service creates `wifi.lock` in a private temporary directory. Without this file, the [panel](../../panel/src/ui/wifi/driver/station.rs) offers only scanning. During connection, the service defers DHCP maintenance and panel replacement. Sensor polling continues independently.
2. When a network is selected, the panel verifies the connection ID and IPv4 acquisition. Only then does it save the network to `/data/etc/wifi/wpa_supplicant.conf`, as the stock firmware does. The selected network stays enabled, the others get `disabled=1`, and its name is written to `/data/etc/wifi/wifi.conf`. The panel treats networks from the stock firmware as saved: they can be connected to without a password and can be forgotten. Blocks the panel does not support, such as WEP and EAP, are carried over unchanged. The file contains access keys and gets 0600 permissions after writing. It must not be included in reports or public repositories. `SAVE_CONFIG` is not used, since it would write an unverified in-memory entry to the file.
   After syncing the temporary file, [storage](../../panel/src/ui/wifi/driver/store.rs) checks for cancellation once more before replacing the configuration. Canceling before this check preserves the previous profile. After replacement, exiting the menu does not undo the completed connection. Cancellation between sync and replacement was tested on a Mac while observing commands to the test radio module.
3. On an error before saving, the panel removes the trial entry and requests a reconnect. If the address has already changed, the service requests a renewal once the connection is restored. Recovery depends on access point availability.
4. After an interrupted operation, `wifi.pending` indicates that reconciliation is needed. The panel removes only entries tagged by the app and keeps the connection for networks that wpa_supplicant loaded from the configuration. A normal panel replacement does not require selecting the network again.
5. "Forget" removes the network block from the configuration and all its entries from wpa_supplicant memory, including those loaded from the file.

Profiles from previous panels in `/data/.local-air/wifi.json` are migrated into the configuration under `wifi.lock` on first launch. The last of them becomes the selected network, and then `wifi.json` is deleted.

At startup of the `upgrade-03` bundle, the [recovery script](../scripts/appliance/appliance-wifi.sh) uses the same `wifi.lock` via BusyBox flock. If the lock is held, it retries later. While `wifi.pending` exists, it does not enable the profile. If `wifi.active` exists or `wifi.json` is non-empty or corrupted, the choice is left to the panel. If the file is absent or after the last network is removed (`[]`), a one-time in-memory launch of the saved stock network is possible. Test `sh ../tools/run.sh test appliance wifi` now checks 23 scenarios in each of the two interpreters on a Mac. On the CGS1 itself, a temporary lock, empty, missing, and non-empty profiles, and an incomplete connection were tested with a mock Wi-Fi client in tmpfs. The network was not switched.

On a cold start, wpa_supplicant itself connects to networks from the configuration, and the panel registers nothing and writes an empty `wifi.attempted`. A `wifi.dhcp` file with the value `renew` means the lease still needs to be checked. A profile number in this file confirms address acquisition during a manual switch.

In the new local build, after a successful wpa_supplicant restart, the [service](../src/supervisor/wifi.rs) resets the old binding of network ID to address and time server under the shared lock. Even if the ID matches, the active DHCP client must renew the lease. A static IPv4 address is preserved. A previous attempt with an active local profile is marked with the word `local` in `wifi.attempted`. Only in this case does the service remove the marker. The [panel](../../panel/src/ui/wifi/driver/station.rs) sees that no marked entries remain, clears `wifi.active`, and leaves network selection to wpa_supplicant, which has reread the configuration. After a regular panel replacement, the marker stays in place.

For the stock profile, the service uses the same script as at boot. It looks up the ID again by exact name match and checks for an `OK` response from the client. On failure, up to 12 checks are available. A busy lock, an unavailable service, and an unfinished panel operation do not consume an attempt. The active connection is not switched. The stock configuration file stays unchanged.

After the "Forget" command for the active network, an empty marker prevents selecting another saved network in this session. For recovery after a failure, `wifi.pending` stores the operation type, and for deletion also the expected number of remaining entries. The panel uses the list size to determine whether the file replacement finished. This marker contains no network names or passwords. On a Mac, both interruption points, a restart with a new network ID, and a client rejection with a `FAIL` response on successful process exit were tested. These changes are not yet installed on the device.

Mac checks run from `station` with `cargo test --release --locked --offline supervisor` and from `panel` with `cargo test --release --locked --offline wifi`. On the device, the A → B → A transitions, IP and DNS checks, turning off the test access point, and history retention while offline still need separate testing.

### Recovery from "Private Cloud"

In the original `ThirdMqttPage.qml`, the second row calls `reconnectNetworkWithCache()`. In the standalone panel, when Wi-Fi is available, tapping refreshes the MQTT status via the local `/health`. When the connection is lost or there is no IPv4 address, a "Restore Wi-Fi" action appears. Navigating to the page and the label changing during a tap do not trigger anything by themselves.

The [panel driver](../../panel/src/ui/wifi/driver/station/reconnect.rs) rereads `STATUS` under `wifi.lock`. For the `DISCONNECTED` and `INACTIVE` states, it verifies that startup has finished and that no operations are pending. It requires a single active configuration from a saved local profile or the stock network with no local profiles. After "Forget", with several enabled networks, or with an unclear response, the panel does not send the command. If a second check still shows a disconnect, the panel requests `RECONNECT` once. Profiles, passwords, and network selection stay the same.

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

Between a save and the next profile check, the old connection may stay open. Before connecting and after taking a snapshot for each message batch, the [publisher](../src/mqtt/mod.rs) checks that the same [settings file](../../crates/mqtt-profile/src/lib.rs) is still at the profile path. Metadata is sufficient for this check. If the file is replaced or deleted, the service rejects new automatic and manual sends over the old connection, removes the send button, and ends the session. In local-air format, `offline` is sent before disconnecting. Messages already queued before the replacement may still reach the previous broker.

The `mqtt_source` field in `/health` takes `profile`, `cli`, or `unavailable`. The `mqtt_revision` field lets you verify that a saved version was applied, and `mqtt_profile_error` reports a read or apply failure. When the publisher is inactive, `mqtt` is `null`. When it is active, this object contains `id`, `port`, `connected`, and `ha_discovery`. For [Qingping mode](MQTT.md#qingping-format), `"format":"qingping"` is also sent, and `ha_discovery` is always off. Actual delivery to a home broker needs separate testing. The local `cargo test --release --locked --offline --bin air-service loopback` test covers CO₂ publishing, a port change, and stopping when sending is disabled, on two temporary TCP sockets.

## Data

`--station` and `--supervise` serve GET on `127.0.0.1:8787`. The port is changed with `--port`. The `--http-bind` option accepts a specific private IPv4 address or loopback. If the address is unavailable, the persistent service retries after 10 s and keeps polling. In a limited test run, a port bind failure returns control immediately. Three persistent threads serve requests. Each connection gets up to 750 ms, but the first request byte must arrive within 200 ms. As a result, idle network connections do not delay `/v1/state` for the display. HTTP has no authentication, and MQTT has no TLS. Keep HTTP on loopback if the local network cannot be trusted.

| Path | Data |
|---|---|
| `/v1/state` | `simulated=false`, `source=direct`, device time in Unix ms, latest snapshot, and channel statuses |
| `/v1/settings` | 2000 ms period, PM2.5 disabled |
| `/v1/history/24h` and `/v1/history/30d` | Local SQLite windows, gaps represented as `null` |
| `/health` | Poll count, sensor status, wlan0 link flag, and MQTT status |

While a channel is warming up, temporarily faulty, or polling has stopped for 6 s, numeric values are hidden. Other ready channels are published independently. Besides the profile, MQTT can be enabled via `--mqtt-port`. The default address is `127.0.0.1`, and a private IPv4 address is also allowed via `--mqtt-host`.

`--mqtt-auth` requires a regular file of up to 4096 bytes with 0600 permissions, with the username and password on separate lines. Point to the file itself, not a symlink. The service rejects files that have additional hard links. Command-line options are not saved to SQLite. Use a dedicated account with access only to the required topics. The password is sent over the network in plain text.

For `--mqtt-id office`, the topic root is `local-air/device/local_air_office`. The device publishes `availability`, `<channel>/availability`, and `<channel>/state`. The default suffix is `cgs1`. The `sim_` prefix is reserved. Readings are published without retain and statuses with retain. After the connection is restored, the current snapshot is sent. History stays on the device. The optional `--ha-discovery` adds five `homeassistant/sensor/local_air_office/<channel>/config` announcements and a subscription to `homeassistant/status`. Learn more about the [MQTT format](MQTT.md).

## Live MQTT over USB

The check requires a running air-service with direct polling, a trustworthy clock, four ready channels, and PM2.5 turned off. Docker on the Mac must have local `eclipse-mosquitto:2` and `ghcr.io/home-assistant/home-assistant:2026.12.2` images. You can specify a different HA version with `--ha-image`. From the `station` directory, run

```sh
sh scripts/arm-cargo.sh build --release --offline --locked --example mqtt-usb
sh ../tools/run.sh check-stream --observe
```

The [check](../../tools/diagnostics/src/mqtt/stream.rs) launches a separate [ARM process](../examples/mqtt_usb/observe.rs) in `/tmp` on the CGS1. It fetches snapshots from `127.0.0.1:18787/v1/state` and uses the stock Rust publisher with the `local_air_lab` ID. Its local socket is bridged over USB to a temporary Mosquitto. The Mosquitto and HA containers share an isolated network stack with no LAN access. The display, collector, sensors, and saved MQTT profile keep running. The test exits automatically and removes the temporary files and port forwarding.

On December 16, Home Assistant 2026.12.2 discovered one device with five entities. Timestamps, units, and values were checked for nine distinct samples on each of the four working channels. The checks covered values in HA, the absence of PM2.5 publications in the `unavailable` state, and the device switching to `offline` when the publisher stopped. Before HA was started, the retained CO₂ configuration was removed from the temporary broker. After the `homeassistant/status online` message, the publisher resent all five configurations, including CO₂. Connecting the production collector to the home broker and manual sending from the LCD still need to be tested on the home network.

On December 17 at 01:45 MSK, after installing collector `588a6e14` and panel `55ec2363`, the `check-stream --observe` check passed with Home Assistant 2026.12.2. For CO₂, temperature, humidity, and TVOC, 12 distinct samples each were checked. The PM2.5 state is `unavailable`. Rediscovery and the temporary publisher going `offline` were confirmed. The checksums of the production profiles did not change.

At the same time, the production collector reported `auth_rejected`. This is the MQTT broker's response during connection setup. The CGS1 log cannot distinguish invalid credentials from denied access. To narrow it down, you need the home broker's log covering the connection time.

## Check on December 15, 15:31–15:33 MSK

In `stream` mode, the device transmitted warmed-up sensor data for 90 s. The link to the test rig used two loopback sockets on the CGS1 and temporary ADB port forwarding over USB. The Mosquitto 2.1.4 broker ran in Docker on the Mac with `--network none`. The home network was not used for data transfer.

- Received 45 cycles, 180 records, 0 errors. 45 CO₂ values, 45 TVOC, 26 temperature, and 26 humidity values were ready after the filter filled. A checkpoint at 866 ppm was saved in the persistent database.
- Early in the run, the connection through the test USB relay dropped. Data collection continued. After stream copying was replaced with an explicit read/write loop, the publisher reconnected. 22 messages were received per channel. All 88 time/value pairs matched the diagnostic SQLite. HTTP returned all five responses. The fixed-second check had already reported a connection error, so the snapshot with the connected broker and the database file were also pulled over USB and verified separately.
- Replaying one consistent snapshot in isolated Home Assistant 2026.12.2 produced one device with 861 ppm CO₂, 23.3 °C, 33.2 %, and 299.87 ppb TVOC. PM2.5 got `unavailable`. On shutdown, the broker received `offline`, and SnowApp took back ttyS0 and the touch display.
- Both SQLite databases passed the integrity check. After the update was installed, the SHA-256 of its own database stayed the same. The `--station` and `--supervise` commands refused to run against the busy UART while SnowApp was running.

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
