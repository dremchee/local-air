<script setup lang="ts">
import Arrow from './Arrow.vue'
import { computed, ref } from 'vue'
import Guide from './Guide.vue'
import { usePromo } from './usePromo'

const { t, href } = usePromo()
const paths = ['state', 'history/24h', 'history/display/30d']
const selected = ref(0)
const command = computed(() => 'curl -fsS http://127.0.0.1:8787/v1/' + paths[selected.value])
const copied = ref('')
async function copy() {
  const value = command.value
  try {
    await navigator.clipboard.writeText(value)
    if (command.value === value) copied.value = 'ok'
  } catch {
    copied.value = 'manual'
  }
}
</script>

<template>
  <Guide section="developers">
    <div>
      <h1>{{ t('Read the local API.', 'Локальный API') }}</h1>
      <p>{{ t('Run the collector on your development machine. Query the current sensor snapshot, 96 quarter-hour slots or daily ranges with display corrections. Each request returns JSON.', 'Запустите сборщик на своём компьютере. Запросите текущие показания, 96 интервалов по 15 минут или суточные диапазоны с поправками экрана. Ответы приходят в JSON.') }}</p>
      <a class="more" :href="href('reference/collector')">{{ t('Collector reference', 'Справочник API') }} <Arrow /></a>
    </div>
    <figure class="example">
      <div class="switches">
        <button v-for="(label, i) in [t('State', 'Сейчас'), t('24 hours', '24 часа'), t('30 days', '30 дней')]" :key="i"
          :aria-pressed="selected === i" @click="selected = i; copied = ''">{{ label }}</button>
      </div>
      <code aria-live="polite">{{ command }}</code>
      <button class="more" @click="copy">{{ copied === 'ok' ? t('Copied', 'Скопировано') : t('Copy command', 'Скопировать команду') }}</button>
      <figcaption role="status">{{ copied === 'manual' ? t('Select and copy the command above.', 'Выделите и скопируйте команду выше.') : t('Example for a running simulator on port 8787', 'Пример для запущенного симулятора на порту 8787') }}</figcaption>
    </figure>
    <div>
      <h2>{{ t('On the monitor', 'На самом приборе') }}</h2>
      <p>{{ t('The on-device collector listens only on 127.0.0.1:18787. Use the authenticated web API for requests from another machine on a trusted LAN.', 'На приборе сборщик слушает только 127.0.0.1:18787. Для запросов с другого компьютера в доверенной сети используйте веб-API с авторизацией.') }}</p>
      <a class="more" :href="href('reference/web-api')">{{ t('Web authentication', 'Авторизация в веб-API') }} <Arrow /></a>
    </div>
    <div>
      <h2>{{ t('Build and sign', 'Сборка и подпись') }}</h2>
      <p>{{ t('Check the assets required for a local build before starting the preview. For Wi-Fi releases, prepare a trusted key and sign the update offline.', 'Перед запуском превью проверьте, какие ресурсы нужны для локальной сборки. Для обновлений по Wi-Fi подготовьте доверенный ключ и подпишите пакет офлайн.') }}</p>
      <div class="row">
        <a class="more" :href="href('build')">{{ t('Build guide', 'Сборка') }} <Arrow /></a>
        <a class="more" :href="href('signing')">{{ t('Signing', 'Подпись') }} <Arrow /></a>
      </div>
    </div>
  </Guide>
</template>
