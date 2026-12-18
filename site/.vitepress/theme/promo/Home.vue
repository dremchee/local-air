<script setup lang="ts">
import Arrow from './Arrow.vue'
import { ref, watchEffect } from 'vue'
import { drawDisplay } from './display'
import { usePromo } from './usePromo'
import Guide from './Guide.vue'

const { t, href } = usePromo()
const screens = [
  ['indoor', 'Now', 'Сейчас'],
  ['co2-24h', '24 hours', '24 часа'],
  ['co2-30d', '30 days', '30 дней'],
]
const selected = ref(0)
const lcd = ref<HTMLCanvasElement>()
watchEffect(() => {
  if (lcd.value) drawDisplay(lcd.value, selected.value)
})
</script>

<template>
  <Guide section="home">
    <div>
      <h1>{{ t('A closer look at your air.', 'Чем вы дышите дома') }}</h1>
      <p>{{ t('Did opening the window help? Pick the 24-hour view to see how CO₂ changed through the day. Switch to 30 days to compare daily highs and lows.', 'Помогло ли проветривание? На суточном графике видно, как менялся CO₂ в течение дня. Переключитесь на 30 дней, чтобы сравнить минимумы и максимумы за разные дни.') }}</p>
      <a class="more" :href="href('interface/history')">{{ t('Explore the touchscreen', 'Обзор интерфейса') }} <Arrow /></a>
    </div>
    <figure class="example">
      <div class="switches">
        <button v-for="([id, en, ru], i) in screens" :key="id" :aria-pressed="selected === i" @click="selected = i">{{ t(en, ru) }}</button>
      </div>
      <canvas ref="lcd" class="display" width="720" height="720" role="img"
        :aria-label="t('CGS1 diagram — ', 'Схема экрана CGS1 — ') + t(screens[selected][1], screens[selected][2])" />
      <figcaption>{{ t('CGS1 diagram with sample readings', 'Схема экрана CGS1 с примерами показаний') }}</figcaption>
    </figure>
    <div>
      <h2>{{ t('Check from your phone', 'Проверяйте с телефона') }}</h2>
      <p>{{ t('Enable web access on the monitor and scan the QR code on your home Wi-Fi. Approve the first sign-in on the CGS1. Change screen brightness, units or weather settings from your browser.', 'Включите веб-доступ на мониторе. Подключите телефон к домашнему Wi-Fi, отсканируйте QR-код и подтвердите первый вход на CGS1. В браузере можно менять яркость, единицы измерения и настройки погоды.') }}</p>
      <a class="more" :href="href('web#login')">{{ t('Connect the web panel', 'Подключить веб-панель') }} <Arrow /></a>
    </div>
    <div>
      <h2>{{ t('Keep the details', 'Вернитесь к замерам') }}</h2>
      <p>{{ t('Both firmwares show a monthly chart. Local Air also saves up to 31 days of individual 15-minute readings. Download a JSON backup to check last Tuesday at 7 pm.', 'Обе прошивки показывают месячный график. Local Air также хранит до 31 дня замеров с шагом 15 минут. Скачайте копию JSON, чтобы узнать показания в прошлый вторник в 19:00.') }}</p>
      <a class="more" :href="href('backup#download-a-copy')">{{ t('Save a backup', 'Сохранить копию') }} <Arrow /></a>
    </div>
  </Guide>
</template>
