# MQTT and optional Home Assistant Discovery

For physical sensors, see [station setup and test results](NETWORK.md). An example root for a real device is `local-air/device/local_air_lab`. Connecting Home Assistant is optional.

## Qingping Format

For compatibility with stock firmware subscriptions, update the service and the panel together. Open **Settings → Private Cloud → Local MQTT → MQTT Format → Qingping**. Return to the editor, check the address and authentication, then save the profile. You can leave both authentication fields empty only if anonymous access is allowed. For [Mosquitto in Home Assistant](https://github.com/home-assistant/addons/blob/master/mosquitto/DOCS.md), you can create a separate MQTT user without administrator rights.

- In the [profile](../../services/mqtt-profile/src/lib.rs), this mode corresponds to `"format":"qingping"`. Older profiles without this field still use the **Local** format. Switching back to it restores the previous Discovery choice. An older service will reject a profile with the new field.
- The [publisher](../src/mqtt/qingping.rs) reads the MAC from `/sys/class/net/wlan0/address`, strips the colons, and converts letters to uppercase. If reading the address fails, publishing does not start. The suffix determines only the MQTT Client ID.
- A single JSON with `"type":"12"` and one point in `sensorData` is sent to `qingping/<MAC>/up`, QoS 1 without retain. The point's time is the time of the last fresh sample in Unix seconds. If there are no samples, the snapshot time is sent along with unavailability statuses. Sending is paused until the time becomes available. The `version` field contains the local-air version.
- The channels are CO₂, PM2.5, temperature, humidity, and TVOC (ppb). Ready readings have `status=0`. For unavailable PM2.5 and PM10, the stock pair `status=3`, `value=99999` is used, which the [HACS handler](https://github.com/mash2k3/qingping_cgs1) recognizes in type 12 messages. The service does not yet have PM10 measurements. For other unavailable channels, the numeric value is omitted. Battery charge and state are taken from sysfs when valid data is present. Each outgoing point can also carry `"illuminance":{"status":0,"value":4}` in lux. This optional Local Air field is omitted on a failed read or an untrusted clock. It does not change the type 12 packet cadence.
- This mode has no Discovery announcements, local-air availability topics, or subscriptions. Existing HA settings are preserved. Previously created entities and retained configurations are not removed automatically. HACS is not required for existing subscriptions. `/down` commands, changing device settings from HA, and history transfer are not implemented.

## Simulation

Three modes can be run from the `Qingping CGS1/station` directory. The last two require a separate test broker on `127.0.0.1`. Port 18883 is shown as an example. Run the commands one at a time.

```sh
cargo run --locked --offline -- --simulate
cargo run --locked --offline -- --simulate --mqtt-port 18883
cargo run --locked --offline -- --simulate --mqtt-port 18883 --ha-discovery
```

The first mode works without a broker. In the second, the [publisher](../src/mqtt/mod.rs) sends telemetry and availability without subscriptions. In the third, the [Home Assistant adapter](../src/mqtt/discovery.rs) also announces entities and listens for HA startup. Home Assistant is not required for collecting measurements, SQLite, or HTTP.

MQTT parameters apply only for the duration of the run and are not written to the database. The `--mqtt-id lab` flag yields the identifier `local_air_sim_lab`. The default suffix is `cgs1`. From 1 to 24 lowercase Latin letters, digits, and underscores are allowed. For concurrent runs, choose different identifiers and HTTP ports. Publishing is disabled with `--at-ms` and `--history`. In `GET /health`, the `mqtt` field is either `null` or contains `id`, `port`, `connected`, and `ha_discovery`.

## Plain MQTT

On the CGS1, the sixth channel is `illuminance` in lux (`lx`). The MQTT worker reads the BH1721 about once a second and on manual sends and discovery announcements. LCD brightness and sleep settings do not affect it. Zero is a valid measurement. The light channel goes offline if the read fails or the clock is untrusted. It comes back online with the next valid, dated reading. The five air channels keep their own freshness checks. Light is absent from the simulator, SQLite history and `/v1/state`.

Example with the identifier `lab`. Instead of `co2`, `pm25`, `temperature`, `humidity`, and `tvoc` are also allowed.

| Topic | Content | QoS | Retain |
|---|---|---|---|
| `local-air/sim/local_air_sim_lab/availability` | `online` or `offline` for the process | 1 | Yes |
| `local-air/sim/local_air_sim_lab/co2/availability` | `online` or `offline` for the channel | 1 | Yes |
| `local-air/sim/local_air_sim_lab/co2/state` | JSON of a new valid sample | 0 | No |

```json
{"simulated":true,"scenario":"warm","sampled_ms":2100,"unit":"ppm","value":747.0}
```

`sampled_ms` is the sample time in virtual milliseconds from the start of the scenario. Subscribers should account for both availability levels. No numeric values are published during warm-up, disconnection, staleness, or failure. A single error does not update the sample timestamp. While a channel is available, a new client receives the value with the next valid sample.

On the device, MQTT and HTTP determine freshness by the time elapsed since measurement (`age_ms`). For example, a PM2.5 sample stays available until 6 seconds elapse, even if automatic sync moves the clock forward by half a second during that time. Moving the clock back does not extend the window. The `sampled_ms` timestamp keeps its original value. If the timestamp is missing or points to the future, MQTT skips the sample. For older snapshots without `age_ms`, the publisher calculates the age from the difference between timestamps.

In the [station snapshot](../src/live/feed.rs), the PM2.5 age includes the wait for I²C and CO₂. The collector checks the active frame against the run number in the saved settings. After PM2.5 is turned off or the run number changes, a new snapshot excludes the old value even between polls. Until the first fresh sample, the channel stays `offline`. This also applies to manual sending, reconnection, and repeated discovery. Messages already sent will remain with recipients. The archive uses the state at the time of measurement.

A separate thread checks the latest snapshot about every 100 ms. Establishing the connection, CONNECT acknowledgment, and the Discovery subscription together get 3 s. In both modes, the `mqtt.connected` field in `GET /health` becomes true after all PUBACKs for the first group of QoS 1 messages are received. This group includes the availability of the device and each channel, plus one configuration per channel when Discovery is enabled. The status confirms exchange with the broker. It does not verify delivery of QoS 0 readings to a specific subscriber.

Each QoS 1 group gets 3 s for acknowledgment. While there are unacknowledged messages, the publisher waits and does not queue new samples. On timeout or connection loss, it closes the connection and retries after 1, 2, 4, then 8 s. After connecting, the current snapshot is sent. The SQLite archive is not transmitted over MQTT. On normal exit, the publisher sends `offline` and waits up to 500 ms for acknowledgments. If they do not arrive, the connection is closed without DISCONNECT so the broker can send the Last Will.

In the new local build, with `mqtt.connected=false`, the `mqtt.error` field in `/health` contains the reason for the last failure. The field is absent before the first error and after a successful acknowledgment. Profile read errors are still reported separately in `mqtt_profile_error`. When passing data to a browser, select the needed fields explicitly. The internal `report_token` is intended only for the panel.

| Code | Reason |
| --- | --- |
| `tcp_refused`, `connect_timeout` | TCP connection refused or connection setup timed out |
| `auth_rejected`, `broker_rejected` | The broker rejected authentication or refused the connection or subscription for another reason |
| `suback_timeout`, `puback_timeout` | No subscription or publish acknowledgment |
| `connection_lost`, `protocol_error`, `request_failed` | Connection loss, protocol error, or error queuing the request |

## Sending readings manually from the display

On a standalone station, open **Settings → Private Cloud → Send Readings**. The button appears when there is an active connection from the local profile. It is hidden when publishing is disabled, when running via CLI, after connection loss, or with an older service. "Refresh Status" only rereads the state. Both actions keep the Wi-Fi connection and the broker profile.

After a tap, the [panel](../../panel/src/app/mqtt/report.rs) sends one request over a [temporary socket](../../services/mqtt-profile/src/report.rs) inside the private session directory. The address for this connection is determined by `mqtt.report_token` in the local `/health`. HTTP requests are still read-only. The address changes on reconnection. Old requests do not carry over to a new broker.

If the socket could not be created, automatic publishing continues. The service retries at most once every two seconds while the connection is acknowledged and the profile is valid. Until the socket opens successfully, the response contains no `report_token`. After recovery, the button appears on a status refresh without reconnecting to the broker.

The [publisher](../src/mqtt/mod.rs) takes the current snapshot. In Qingping mode, the button resends one type 12 packet. In **Local** mode, only ready fresh measurements with the original `sampled_ms` are resent to the `local-air/device/<id>/<channel>/state` topics. Values are sent without retain. The manual group uses QoS 1, and automatic value sending keeps QoS 0. The publisher reads the light sensor again and reuses the latest air samples. Readings during warm-up, with a disconnected sensor, or with unreliable clocks are excluded.

- "Broker accepted readings" means all PUBACKs for the group were received. Receipt of data in Home Assistant is verified separately.
- "No fresh readings" means the snapshot contains no valid channels.
- "No acknowledgment from broker" means the result is unknown. Some messages may have already arrived. When the connection changes, the panel clears the old notification.

The [local broker test](../src/server/physical/mqtt_settings/loopback.rs) verified separate acknowledgments for CO₂, PM2.5, and temperature, skipping of expired readings, timeout, socket address change, and the absence of a delayed retry. The panel test verified double tap, cancellation, and a connection change between press and release. Separately, on a Mac, egui input, the socket, the publisher, and a temporary Mosquitto were combined on 127.0.0.1. The subscriber connected after the initial broadcast. With two quick taps, it received one CO₂ message with the test value of 680 ppm and the original timestamp of 1797336000000 ms. The button has not yet been tested on an actual CGS1.

When testing a profile change on a Mac, two separate Mosquitto instances ran on temporary ports 127.0.0.1. Both connections had the same client ID. The first broker received the original 680 ppm. Immediately after the second address was saved, the test updated the sample and simulated a double tap in egui with the previous session ID. The first broker received only `offline` after the original sample. The second received 747 ppm automatically with QoS 0 and once with QoS 1 after a new double tap. In both publications, the sample time was 1797336001000 ms. After MQTT was disabled, the second broker also received `offline`.

To repeat the protocol test with two test TCP sockets, run `cargo test --release --locked --offline --bin air-service saved_profile_stops`. In the [test](../src/server/physical/mqtt_settings/loopback.rs), applying the new profile is intentionally delayed until the first broker disconnects.

## Home Assistant

Only with `--ha-discovery` are five retained `homeassistant/sensor/local_air_sim_lab/<channel>/config` messages added. The entities have different `unique_id` values and one device identifier. A disabled PM2.5 stays in the registry as `unavailable`. Values expire after 10 real seconds without a fresh message. On a new `online` in `homeassistant/status`, the publisher resends the configuration, availability, and current readings. A retained message with the RETAIN flag on subscription is already covered by the initial send. The [station profile test](../src/server/physical/mqtt_settings/loopback.rs) verifies the difference according to [MQTT 3.1.1, section 3.3.1.3](https://docs.oasis-open.org/mqtt/mqtt/v3.1.1/os/mqtt-v3.1.1-os.html). There are no control commands. See [MQTT Discovery](https://www.home-assistant.io/integrations/mqtt/#mqtt-discovery) and [sensor classes](https://www.home-assistant.io/integrations/sensor/#device-class).

Running without `--ha-discovery` does not remove previously retained announcements from the broker. For an independent experiment, use a clean test broker or a new `--mqtt-id`. The simulator connection is limited to IPv4 loopback, without TLS or passwords. The production network, the OEM MQTT profile, and clouds are not used.

## Isolated testing

```sh
cargo build --locked --offline
cargo test --locked --offline mqtt
docker pull eclipse-mosquitto:2
sh ../tools/run.sh check-mqtt
docker pull ghcr.io/home-assistant/home-assistant:2026.12.2
sh ../tools/run.sh check-mqtt --ha ghcr.io/home-assistant/home-assistant:2026.12.2
```

Downloading the images requires internet access. The [test utility](../../tools/diagnostics/src/mqtt/mod.rs) creates a temporary internal Docker network with no published ports, a separate Mosquitto instance, and a temporary SQLite database. The client reaches the broker's loopback through `docker exec`. The script checks startup and the first history write without a broker, Discovery recovery on an HA message, history writes while the broker is stopped, reconnection, Last Will, and a clean exit. The `--ha` option also runs an [entity registry check](../../tools/diagnostics/src/mqtt/ha.rs) in a clean HA Core instance with the virtual PM2.5 disabled and enabled. The containers and network are removed after the check. Downloaded images remain in Docker.

Testing without Docker requires `mosquitto`, `mosquitto_pub`, and `mosquitto_sub` in PATH.

```sh
cargo build --release --locked --offline
sh ../tools/run.sh check-mqtt --native --binary ../target/release/air-service
```

In this mode, the script starts a separate Mosquitto instance on temporary port 127.0.0.1. The client configuration, broker, and database are created in a temporary directory. The script simulates an HA startup with an `online` message. Checking the registry in HA itself requires a separate run with `--ha`. On a Mac with Mosquitto 2.0.23, eight checks passed. After a crash, the simulator starts with the previous database and no broker. The script checks the saved settings, SQLite integrity, and all 96 intervals for each of the five channels over HTTP, including gaps. After the virtual PM2.5 is enabled, the earlier intervals remain empty. At normal speed, the script compares values, units, and sample timestamps for all five channels between MQTT and HTTP.

Mosquitto 2.1.4 and Home Assistant 2026.12.2 were tested on a Mac. On the Mac and the CGS1, the [protocol test](../tests/service/mqtt.rs) checks both modes with a simulated broker on loopback. No broker was installed on the production CGS1.

With a 350 ms CONNACK delay, the old version dropped the TCP connection before receiving a response. In the new version, the [protocol check](../tests/service/mqtt.rs) on a Mac confirms that the connection is kept and the current snapshot is published. When the broker is completely silent, the check covers continued polling, a retry, and interruption of the wait on exit.

## Running without a network

The [ARM network test](../../tools/diagnostics/src/mqtt/offline.rs) requires the two images from the previous section, Docker with ARMv7 support, and [configured cross-compilation](../scripts/arm-cargo.sh). It uses `socat`, `wget`, `awk`, and `sh` from the HA image. Home Assistant itself runs only in the separate check with `--ha`.

```sh
sh scripts/arm-cargo.sh build --release --locked --offline --bin air-service
sh ../tools/run.sh check-offline --binary ../target/armv7-unknown-linux-musleabihf/release/air-service
```

On December 16, the ARM binary `2bc72504` was tested on a Mac. Its SHA-256 matched the binary of the running collector on the CGS1. In Docker, this binary was run with `--simulate`, a 120x speedup, and PM2.5 disabled. Both networks are isolated from the internet.

1. When started with only the `lo` interface, HTTP and polling of the four virtual sensors kept working. A new quarter-hour with a gap for PM2.5 appeared in SQLite.
2. On network A, the station sent data to Mosquitto through a TCP proxy. After switching to network B with no broker, recording and polling continued. On network A, the broker published `offline` via Last Will.
3. After returning to network A, the process PID and start time matched. On both connections, the check covered station status, availability of all five channels, and 16 readings messages. For CO₂, temperature, humidity, and TVOC, the check covered units of measurement and the presence of a sample with a timestamp newer than the last one before connecting. PM2.5 stayed `offline` and had no values in the sample.

The connection uses a numeric IPv4 address. DNS changes, Wi-Fi on the CGS1 itself, and restoring the connection to the home broker require separate testing.
