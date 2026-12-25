---
title: Qingping compatibility format
description: MQTT topics, message fields and limitations of the Qingping compatibility format.
---

[← MQTT and Home Assistant](../mqtt.md)

# Qingping compatibility format {#qingping-compatibility-format}

If an existing Home Assistant installation uses Qingping-style subscriptions, switch the Local Air MQTT format to **Qingping** on a compatible collector and panel. This mode publishes a type 12 message to `qingping/<MAC>/up` with QoS 1 and no retain. The device's actual wlan0 MAC is written in uppercase without separators. The chosen suffix still determines the MQTT Client ID.

The payload has a top-level `type` of `"12"` and a `sensorData` array containing a single point. Timestamps use Unix **seconds**. A ready channel has `status: 0` and its value. Missing particles PM2.5 and PM10 use `status: 3, value: 99999`; unsupported PM10 is always missing. Other unavailable channels omit their numeric value. Consumers should respect the status. Battery value and a discharge, charge or full status are included when system data is valid.

Local Air adds `sensorData[0].illuminance.value` in lux when the BH1721 reading and clock are valid. Existing subscribers may need configuration to use this extra field.

This mode provides compatibility with existing subscriptions and does not announce Local Discovery configurations or Local availability topics. Existing retained announcements and entity registrations are not removed by switching formats. MQTT control commands, history transfer and the Qingping `/down` channel are outside the current implementation.
