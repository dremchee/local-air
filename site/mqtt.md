---
title: MQTT and Home Assistant
description: Connect Local Air to a local MQTT broker, discover entities in Home Assistant and troubleshoot readings.
---

# MQTT and Home Assistant

Local Air can publish the five indoor sensor readings to an MQTT broker in your local network. Home Assistant is optional. Sensor polling, the screen and local SQLite history continue when the broker is unavailable.

## Connect to a broker {#connect-to-a-broker}

1. Set up an MQTT broker such as Mosquitto on a computer, NAS or Home Assistant installation in the same network.
2. Create a dedicated MQTT account with permission to publish the device's telemetry and discovery topics. If you explicitly allow anonymous access on the broker, leave both credential fields empty.
3. On CGS1 open **Settings → Private cloud → Local MQTT**, or open the **MQTT** section in the [web interface](./web).
4. Enter the broker's private IPv4 address and port (commonly 1883). Choose a unique device suffix, for example `living_room`, and enter the broker account credentials.
5. Select the **Local** format and enable **Home Assistant Discovery** if automatic entities are wanted. Save the profile with publication enabled.
6. Check the connection status after saving. It may take several seconds for the station to apply the profile and establish the connection.
7. In Home Assistant configure the MQTT integration to use the same broker. The discovered device and its entities appear under the MQTT integration.

The broker address must be a private IPv4 address or loopback. A physical device suffix contains 1–24 lowercase Latin letters, digits or underscores. The `sim_` prefix is reserved for simulations. The generated MQTT Client ID is `local_air_<suffix>`. Use a different suffix for every device connected to the same broker.

The MQTT username and password are a pair. They support up to 64 and 128 bytes respectively. When changing the broker address, port or username, re-enter the broker password. Saved passwords are never returned by the web API.

::: warning Local network
MQTT uses an unencrypted connection. Keep the broker within a trusted network, restrict access to its ports, and choose a separate MQTT password. The Local Air web password, MQTT account and Home Assistant login are separate credentials.
:::

## Local message format {#local-message-format}

With suffix `living_room`, the real device's topic root is `local-air/device/local_air_living_room`.

| Channel key | Measurement | Unit |
| --- | --- | --- |
| `co2` | Carbon dioxide | ppm |
| `pm25` | Fine particles PM2.5 | μg/m³ |
| `temperature` | Temperature | °C |
| `humidity` | Relative humidity | % |
| `tvoc` | Total volatile organic compounds | ppb |

The values use the collector's base units. The user display corrections and display unit changes are applied separately to the LCD and web history. MQTT does not apply those user display corrections.

| Topic relative to root | Payload | QoS | Retained |
| --- | --- | --- | --- |
| `availability` | `online` or `offline` for the collector | 1 | Yes |
| `co2/availability` | `online` or `offline` for the channel | 1 | Yes |
| `co2/state` | JSON with a fresh numeric reading | 0 (automatic), 1 (manual report) | No |

The five channel keys share the same topic structure. An example CO₂ state message with illustrative measurements and a timestamp in Unix milliseconds follows.

```json
{
  "simulated": false,
  "sampled_ms": 1800000000000,
  "unit": "ppm",
  "value": 747.0
}
```

Consumers should consider both the device and the channel availability. During sensor warm-up, disablement, faults, stale measurements or when the clock cannot provide trusted timestamps, numeric messages are omitted. A newly subscribed client receives a state when the next valid measurement is published. The broker can retain availability while the previous numeric state has expired.

The collector checks freshness against the measurement age and the sensor-specific expiry. A clock adjustment does not extend a sample's lifetime. Zero is a valid measurement; missing measurements should remain missing.

### Observe a broker {#observe-a-broker}

For an isolated test broker on your computer that explicitly permits anonymous subscriptions, a read-only subscriber can display the topic names and payloads.

```sh
mosquitto_sub -h 127.0.0.1 -p 18883 -v \
  -t 'local-air/device/local_air_living_room/#'
```

Replace the address, port and suffix with your actual broker parameters when appropriate. For an authenticated broker, configure credentials privately in your MQTT client. Avoid putting passwords in terminal history or published configuration examples. In Home Assistant, MQTT's **Listen to a topic** diagnostic can subscribe to the same wildcard.

To use simulated readings without connecting a physical device, start the collector from the `station/` directory with the same isolated broker already running.

```sh
cargo run --locked --offline -- --simulate --mqtt-port 18883 --mqtt-id lab --ha-discovery
```

Subscribe to the simulator's separate topic namespace in another terminal.

```sh
mosquitto_sub -h 127.0.0.1 -p 18883 -v \
  -t 'local-air/sim/local_air_sim_lab/#'
```

MQTT settings supplied to the simulator apply only to that process. Its timestamps are virtual milliseconds and its readings have `simulated:true`. Keep the test broker separate from production Home Assistant.

## Home Assistant Discovery {#home-assistant-discovery}

Automatic discovery requires the Local format and an enabled Discovery option. The station announces five sensor configurations with retained QoS 1 messages under these topics.

```text
homeassistant/sensor/local_air_living_room/co2/config
homeassistant/sensor/local_air_living_room/pm25/config
homeassistant/sensor/local_air_living_room/temperature/config
homeassistant/sensor/local_air_living_room/humidity/config
homeassistant/sensor/local_air_living_room/tvoc/config
```

Each announcement provides a distinct unique ID, the shared device identifier, state topic, unit, measurement device class, and both availability topics. The sensor expires after 10 seconds without a state update. On a new Home Assistant `online` message in `homeassistant/status`, Local Air resends discovery, availability and current readings.

When Discovery is disabled or the device suffix changes, previous retained announcements can remain at the broker. Inspect and remove only the stale discovery entries belonging to the retired device using the broker's administration interface. An MQTT suffix change also changes entity unique IDs.

### Manual Home Assistant sensor {#manual-home-assistant-sensor}

If you manage entities manually, use the same state and availability topics. This example adds a single CO₂ sensor in Home Assistant YAML for the `living_room` device. Leave automatic Discovery disabled for that entity's device to avoid a duplicate. Merge this block into any existing `mqtt:` configuration.

```yaml
mqtt:
  sensor:
    - name: "CGS1 CO2"
      unique_id: "manual_cgs1_living_room_co2"
      state_topic: "local-air/device/local_air_living_room/co2/state"
      value_template: "{{ value_json.value }}"
      unit_of_measurement: "ppm"
      device_class: carbon_dioxide
      state_class: measurement
      availability_mode: all
      availability:
        - topic: "local-air/device/local_air_living_room/availability"
        - topic: "local-air/device/local_air_living_room/co2/availability"
      expire_after: 10
```

## Qingping compatibility format {#qingping-compatibility-format}

If an existing Home Assistant installation uses Qingping-style subscriptions, switch the Local Air MQTT format to **Qingping** on a compatible collector and panel. This mode publishes a type 12 message to `qingping/<MAC>/up` with QoS 1 and no retain. The device's actual wlan0 MAC is written in uppercase without separators. The chosen suffix still determines the MQTT Client ID.

The payload has a top-level `type` of `"12"` and a `sensorData` array containing a single point. Timestamps use Unix **seconds**. A ready channel has `status: 0` and its value. Missing particles PM2.5 and PM10 use `status: 3, value: 99999`; unsupported PM10 is always missing. Other unavailable channels omit their numeric value. Consumers should respect the status. Battery value and a discharge, charge or full status are included when system data is valid.

This mode provides compatibility with existing subscriptions and does not announce Local Discovery configurations or Local availability topics. Existing retained announcements and entity registrations are not removed by switching formats. MQTT control commands, history transfer and the Qingping `/down` channel are outside the current implementation.

## Send readings manually {#send-readings-manually}

On a connected Local profile, open **Settings → Private cloud → Send readings** or use the matching action in the browser MQTT section. The station sends the current valid readings again at QoS 1. The original sample timestamps are preserved. In Qingping mode it repeats the current type 12 packet.

A broker acknowledgement confirms receipt of the MQTT publications by the broker. Check the display within Home Assistant separately to confirm that it consumed the messages. **No fresh readings** indicates that there were no suitable measurements to publish. **No broker acknowledgement** means the delivery result is uncertain; some messages may have arrived.

## Connection diagnostics {#connection-diagnostics}

Open the browser's MQTT status and compare the profile revision with the active revision. After the profile is written, establishing and acknowledging the broker connection is a separate operation. See the [HTTP API reference](./reference#read-only-web-endpoints) for the status response.

| Symptom or diagnostic code | What to check |
| --- | --- |
| `tcp_refused`, `connect_timeout` | Broker IP and port, firewall, network routing and the broker service |
| `auth_rejected`, `broker_rejected` | Username, password, broker authorization and topic access |
| `suback_timeout`, `puback_timeout` | Broker health, network stability and acknowledgement handling |
| `connection_lost`, `protocol_error`, `request_failed` | Broker logs and whether the device is still connected to Wi-Fi |
| Broker connected but one entity is unavailable | Sensor enabled state, warm-up, measurement age and trusted clock |
| MQTT connected but no entities in Home Assistant | Same broker in HA, Local format, Discovery enabled and topic permissions |
| State and active profile revisions differ | Allow the profile to apply, then check the reported profile error |

A broker outage triggers automatic reconnect attempts with delays of 1, 2, 4 and then 8 seconds. After reconnect, the station sends the current state. Historical SQLite data stays on the CGS1 and is available in its [web interface](./web).

For tests without hardware, see [build and simulation](./build). Implementation details live in `station/docs/MQTT.md`, `station/src/mqtt/`, `crates/mqtt-profile/src/lib.rs` and `API.md`.
