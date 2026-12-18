<script setup lang="ts">
import { hardwareFacts } from './facts'
import Arrow from './Arrow.vue'
import { computed } from 'vue'
import { usePromo } from './usePromo'

const { t, href } = usePromo()
const differences = computed(() => [
  {
    task: t('Phone access', 'С телефона'),
    stock: t('Qingping Home or Mi Home, depending on your region and setup.', 'Qingping Home или Mi Home. Доступность зависит от региона и настроек.'),
    local: t('Open the monitor’s address in your browser. Change settings and view charts on your LAN without a vendor account.', 'Откройте адрес монитора в браузере. Смотрите графики и меняйте настройки в домашней сети без аккаунта производителя.'),
    link: 'home',
  },
  {
    task: 'Home Assistant',
    stock: t('Private Access supports MQTT. Use a compatible integration or configure the sensors manually.', 'MQTT доступен через Private Access. Нужна совместимая интеграция или ручная настройка датчиков.'),
    local: t('Set your broker on the display. In Local mode, MQTT Discovery adds five sensors and tracks availability separately for each.', 'Укажите брокер на дисплее. В режиме Local MQTT Discovery добавит пять датчиков. У каждого будет свой статус доступности.'),
    link: 'home-assistant',
  },
  {
    task: t('Data access', 'Доступ к данным'),
    stock: t('The factory app manages history. The 30-day chart shows daily highs and lows.', 'Историей управляет штатное приложение. На месячном графике видны суточные минимумы и максимумы.'),
    local: t('Read samples through the local API or export JSON. Fill gaps from a backup without overwriting existing readings.', 'Читайте данные через локальный API или выгружайте JSON. Заполняйте пробелы из копии без перезаписи замеров.'),
    link: 'developers',
  },
  {
    task: t('Vendor services', 'Сервисы Qingping'),
    stock: t('Keep stock if you need remote access through vendor apps or prefer factory updates.', 'Оставьте штатную систему, если пользуетесь удалённым доступом через облако или обновлениями производителя.'),
    local: t('Vendor integrations are inactive while Local Air runs. After setup you can install signed updates over Wi-Fi.', 'Пока работает Local Air, интеграции производителя отключены. После настройки можно устанавливать подписанные обновления по Wi-Fi.'),
    link: 'ota',
  },
])
</script>

<template>
  <section id="compare" class="differences" aria-labelledby="compare-title">
    <header class="mast">
      <h2 id="compare-title">{{ t('Compare', 'Сравнение') }}</h2>
      <span class="index" aria-hidden="true">06</span>
    </header>
    <div class="compare-head" aria-hidden="true">
      <span></span><span>Stock CGS1</span><span>Local Air</span>
    </div>
    <div v-for="item in differences" :key="item.link" class="difference">
      <h3><a :href="href(item.link)">{{ item.task }} <Arrow /></a></h3>
      <p><strong>Stock CGS1</strong> {{ item.stock }}</p>
      <p><strong>Local Air</strong> {{ item.local }}</p>
    </div>
    <p class="network">{{ t('Use HTTP and MQTT on a trusted LAN. Weather, city search and public time servers can use the internet.', 'Используйте HTTP и MQTT в доверенной сети. Погода, поиск городов и общедоступные серверы времени могут обращаться к интернету.') }}</p>
    <details class="hardware-list">
      <summary>
        <span>{{ t('CGS1 hardware · first generation', 'Характеристики CGS1 первой ревизии') }}</span>
        <svg aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5">
          <path d="M3 7.5 12 16.5 21 7.5" />
        </svg>
      </summary>
      <dl>
        <div v-for="note in hardwareFacts(t)" :key="note.title">
          <dt>{{ note.title }}</dt>
          <dd>{{ note.detail }}</dd>
        </div>
      </dl>
    </details>
  </section>
</template>
