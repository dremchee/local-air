<script setup lang="ts">
import Arrow from './Arrow.vue'
import { ref } from 'vue'
import Guide from './Guide.vue'
import { usePromo } from './usePromo'

const { t, href } = usePromo()
const warming = ref(true)
</script>

<template>
  <Guide section="home-assistant">
    <div>
      <h1>{{ t('Five sensors in Home Assistant.', 'Пять датчиков в Home Assistant') }}</h1>
      <p>{{ t('Connect Local Air and the Home Assistant MQTT integration to the same broker. Select Local format and turn on Discovery. All five sensors appear under one device.', 'Подключите Local Air и интеграцию MQTT в Home Assistant к одному брокеру. Выберите формат Local и включите Discovery. Все пять датчиков появятся у одного устройства.') }}</p>
      <a class="more" :href="href('mqtt/home-assistant')">{{ t('Set up Discovery', 'Настроить Discovery') }} <Arrow /></a>
    </div>
    <figure class="example">
      <div class="switches">
        <button :aria-pressed="warming" @click="warming = true">{{ t('CO₂ warming up', 'Прогрев CO₂') }}</button>
        <button :aria-pressed="!warming" @click="warming = false">{{ t('CO₂ ready', 'CO₂ готов') }}</button>
      </div>
      <dl class="readings">
        <dt>CO₂</dt><dd aria-live="polite">{{ warming ? t('Unavailable', 'Недоступен') : '628 ppm' }}</dd>
        <dt>PM2.5</dt><dd>{{ t('9 µg/m³', '9 мкг/м³') }}</dd>
        <dt>tVOC</dt><dd>82 ppb</dd>
        <dt>{{ t('Temperature', 'Температура') }}</dt><dd>{{ t('22.7 °C', '22,7 °C') }}</dd>
        <dt>{{ t('Humidity', 'Влажность') }}</dt><dd>47 %</dd>
      </dl>
      <figcaption>{{ t('Example sensor states in Local mode', 'Пример состояний датчиков в режиме Local') }}</figcaption>
    </figure>
    <div>
      <h2>{{ t('Wait for fresh CO₂', 'Дождитесь свежего замера CO₂') }}</h2>
      <p>{{ t('While CO₂ warms up, its channel reports unavailable. Temperature and humidity keep updating. Have your ventilation automation wait for a fresh number before it changes fan speed.', 'Пока датчик CO₂ прогревается, он помечен как недоступный. Температура и влажность продолжают обновляться. Настройте вентиляцию так, чтобы она меняла скорость только после свежего замера.') }}</p>
      <a class="more" :href="href('mqtt/messages')">{{ t('See MQTT topics', 'Посмотреть топики MQTT') }} <Arrow /></a>
    </div>
    <div>
      <h2>{{ t('Already using Qingping MQTT?', 'Уже используете MQTT Qingping?') }}</h2>
      <p>{{ t('Keep your subscriptions with Qingping format. Switch to Local for automatic discovery. If the broker goes offline, the CGS1 keeps recording locally and resumes live messages when it reconnects.', 'Формат Qingping сохранит ваши подписки. Для автообнаружения выберите Local. Если брокер отключится, CGS1 продолжит записывать историю и возобновит передачу текущих данных после подключения.') }}</p>
      <a class="more" :href="href('mqtt/qingping')">{{ t('Compare formats', 'Сравнить форматы') }} <Arrow /></a>
    </div>
  </Guide>
</template>
