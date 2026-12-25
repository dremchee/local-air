---
title: Home Assistant Discovery
description: Automatic MQTT discovery and manual Home Assistant sensor configuration.
---

[← MQTT and Home Assistant](../mqtt.md)

# Home Assistant Discovery {#home-assistant-discovery}

Automatic discovery requires the Local format and an enabled Discovery option. The broker retains one QoS 1 configuration per sensor. Version 0.2.17 publishes the first five. Builds with [ambient light support](./messages#illuminance) also announce `Illuminance` on the same CGS1 device with device class `illuminance` and unit `lx`.

```text
homeassistant/sensor/local_air_living_room/co2/config
homeassistant/sensor/local_air_living_room/pm25/config
homeassistant/sensor/local_air_living_room/temperature/config
homeassistant/sensor/local_air_living_room/humidity/config
homeassistant/sensor/local_air_living_room/tvoc/config
homeassistant/sensor/local_air_living_room/illuminance/config
```

Each announcement provides a distinct unique ID, the shared device identifier, state topic, unit, measurement device class, and both availability topics. The sensor expires after 10 seconds without a state update. On a new Home Assistant `online` message in `homeassistant/status`, Local Air resends discovery, availability and current readings.

When Discovery is disabled or the device suffix changes, previous retained announcements can remain at the broker. Inspect and remove only the stale discovery entries belonging to the retired device using the broker's administration interface. An MQTT suffix change also changes entity unique IDs.

## Manual Home Assistant sensor {#manual-home-assistant-sensor}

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
