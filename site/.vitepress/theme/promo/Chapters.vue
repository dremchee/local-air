<script setup lang="ts">
import Arrow from './Arrow.vue'
import { usePromo } from './usePromo'

const { t, href } = usePromo()
</script>

<template>
  <div class="scene-slot">
    <section class="chapter history" aria-labelledby="history-title">
      <header class="mast">
        <h2 id="history-title">{{ t('Data', 'Архив') }} <span>{{ t('15-minute', 'Шаг записи') }}<br>{{ t('history', '15 минут') }}</span></h2>
        <span class="index" aria-hidden="true">02</span>
      </header>
      <div class="scales">
        <div v-for="days in [1, 31]" :key="days">
          <h3>{{ days === 1 ? 'Stock CGS1' : 'Local Air' }}</h3>
          <div class="scale" aria-hidden="true">
            <i v-for="n in 31" :key="n" :style="{ '--tick': n / 31 }" :class="{ recorded: n <= days }" />
          </div>
          <p v-if="days === 1">{{ t('24 hours of readings on the CGS1 we tested. Daily highs and lows for 30 days.', 'На проверенном CGS1 замеры хранятся сутки. За 30 дней остаются суточные минимумы и максимумы.') }}</p>
          <p v-else>{{ t('Up to 31 days of readings. Export the full history as JSON to see how CO₂ changed after you opened a window last week.', 'До 31 дня замеров. В выгрузке JSON можно проверить, как менялся CO₂ после проветривания неделю назад.') }}</p>
        </div>
      </div>
    </section>
  </div>

  <div class="scene-slot">
    <section class="chapter lcd">
      <header class="mast">
        <h2>LCD <span>720 × 720<br>{{ t('touchscreen', 'сенсорный экран') }}</span></h2>
        <span class="index" aria-hidden="true">03</span>
      </header>
      <div class="side-notes">
        <p><strong>96</strong>{{ t('intervals per day', 'интервалов за сутки') }}</p>
        <p><strong>30</strong>{{ t('days on the chart', 'дней на графике') }}</p>
      </div>
      <div class="scales">
        <div>
          <h3>Stock CGS1</h3>
          <p>{{ t('See current readings, a day of measurements and a month of daily ranges on the display.', 'На экране видны текущие показания, измерения за сутки и диапазоны за месяц.') }}</p>
        </div>
        <div>
          <h3><a :href="href('home')">Local Air <Arrow /></a></h3>
          <p>{{ t('Open the same charts on your phone over Wi-Fi. Inspect any of the 96 daily intervals without a vendor account.', 'Откройте те же графики на телефоне по Wi-Fi. Изучите любой из 96 интервалов за сутки без аккаунта производителя.') }}</p>
        </div>
      </div>
    </section>
  </div>

  <div class="scene-slot">
    <section class="chapter mqtt">
      <header class="mast">
        <h2>MQTT <span>Home<br>Assistant</span></h2>
        <span class="index" aria-hidden="true">04</span>
      </header>
      <div class="channels">
        <div v-for="([name,value]) in [
          ['CO₂', '628 ppm'], ['PM2.5', t('9 µg/m³','9 мкг/м³')], ['tVOC','82 ppb'],
          [t('Temperature','Температура'),t('22.7 °C','22,7 °C')], [t('Humidity','Влажность'),'47 %'],
        ]" :key="name">
          <span>{{ name }}</span><strong>{{ value }}</strong>
        </div>
      </div>
      <p class="sample">{{ t('Example readings from five independent channels', 'Пример показаний пяти независимых каналов') }}</p>
      <div class="scales">
        <div>
          <h3>Stock CGS1</h3>
          <p>{{ t('Use Private Access with a compatible integration or map MQTT messages to sensors yourself.', 'Подключите Private Access через совместимую интеграцию или вручную сопоставьте сообщения MQTT с датчиками.') }}</p>
        </div>
        <div>
          <h3><a :href="href('home-assistant')">Local Air <Arrow /></a></h3>
          <p>{{ t('Discovery adds five sensors in Local mode. While CO₂ warms up, the other four can keep reporting.', 'В режиме Local функция Discovery добавит пять датчиков. Пока CO₂ прогревается, остальные четыре могут передавать данные.') }}</p>
        </div>
      </div>
    </section>
  </div>

  <div class="scene-slot">
    <section class="chapter trial">
      <header class="mast">
        <h2>USB <span>{{ t('First','Первый') }}<br>{{ t('boot','запуск') }}</span></h2>
        <span class="index" aria-hidden="true">05</span>
      </header>
      <div class="side-notes">
        <p><strong>1</strong>{{ t('trial boot', 'пробный запуск') }}</p>
        <p><strong>2</strong>{{ t('startup options', 'варианта запуска') }}</p>
      </div>
      <div class="scales">
        <div>
          <h3>{{ t('Restart', 'Перезапуск') }}</h3>
          <p>{{ t('Skip keep during the trial. The next boot brings back your previous interface.', 'Пропустите команду keep во время проверки. При следующей загрузке вернётся прежний интерфейс.') }}</p>
        </div>
        <div>
          <h3><a :href="href('install#keep')">{{ t('Keep Local Air', 'Оставить Local Air') }} <Arrow /></a></h3>
          <p>{{ t('Check the sensors and touch controls, then run keep while the trial is active. The kernel and bootloader stay in place.', 'Проверьте датчики и экран. Выполните keep до конца пробного запуска. Ядро и загрузчик останутся на месте.') }}</p>
        </div>
      </div>
    </section>
  </div>
</template>
