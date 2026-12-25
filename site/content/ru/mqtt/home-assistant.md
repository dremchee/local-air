---
title: Home Assistant Discovery
description: Автоматическое обнаружение MQTT и ручная настройка датчиков Home Assistant.
---

[← MQTT и Home Assistant](../mqtt.md)

# Home Assistant Discovery {#home-assistant-discovery}

Для автообнаружения включите Discovery в формате Local. Брокер сохраняет по одному сообщению конфигурации с QoS 1 для каждого датчика. Версия 0.2.17 публикует первые пять. В сборках с [поддержкой освещённости](./messages#illuminance) к тому же CGS1 добавляется датчик `Illuminance` с классом `illuminance` и единицей измерения `lx`.

```text
homeassistant/sensor/local_air_living_room/co2/config
homeassistant/sensor/local_air_living_room/pm25/config
homeassistant/sensor/local_air_living_room/temperature/config
homeassistant/sensor/local_air_living_room/humidity/config
homeassistant/sensor/local_air_living_room/tvoc/config
homeassistant/sensor/local_air_living_room/illuminance/config
```

Каждое объявление содержит уникальный идентификатор датчика, общий идентификатор устройства, тему значения, единицу, класс измерения и обе темы доступности. При отсутствии свежих сообщений значение истекает через 10 секунд. При новом сообщении `online` в `homeassistant/status` Local Air повторяет конфигурации, доступность и актуальные значения.

Если Discovery отключили или сменили суффикс, старые retained-конфигурации могут остаться на брокере. Проверьте и удалите через средство управления брокером только устаревшие конфигурации соответствующего прибора. Смена суффикса меняет уникальные идентификаторы сущностей.

## Датчик Home Assistant вручную {#manual-home-assistant-sensor}

Если сущности настраиваются вручную, используйте те же темы значения и доступности. Пример одного датчика CO₂ для `living_room` в YAML Home Assistant. Discovery у этого прибора оставьте выключенным, чтобы избежать дублирования. Объедините блок с уже имеющейся конфигурацией `mqtt:`.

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
