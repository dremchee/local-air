<script setup lang="ts">
import { computed } from 'vue'
import battery from '@panel/assets/battery-frame.svg'
import wifi from '@panel/assets/wifi_signal4.svg'
import history from '@panel/assets/button_history.svg'
import enter from '@panel/assets/enter.svg'
import promo from '../locales/en/promo'
import copy from '../locales/en/setup'

const props = defineProps<{ stock: boolean }>()
const reading = promo.readings
const metrics = computed(() => [
  [reading.humidity, props.stock ? reading.humidityValue : '46.5', '%'],
  ['tVOC', props.stock ? '82' : '128', 'ppb'],
  [reading.temperature, props.stock ? reading.temperatureValue : '23.8', '°C'],
  ['PM2.5', props.stock ? '9' : '7', reading.pmUnit],
])
</script>

<template>
  <svg>
    <g v-if="stock">
      <text x="31" y="46" font-size="34">10:24</text>
      <path d="M527 52v-7m11 7V37m11 15V29m11 23V21 M30 80H690" />
      <image :href="battery" x="602" y="24" width="72" height="33" />
      <rect x="609" y="31" width="44" height="19" rx="4" />
      <text x="30" y="128" font-size="45">CO₂</text>
      <text x="530" y="128" font-size="42">{{ reading.normal }}</text>
      <text x="22" y="260" font-size="237" fill="none" stroke="currentColor" stroke-width="3">628</text>
      <text x="444" y="320" font-size="49">ppm</text>
      <path d="M30 386H690 M359 413V688 M30 550H690" />
    </g>
    <g v-else>
      <image :href="wifi" x="28" y="30" width="43" height="30" />
      <image :href="battery" x="618" y="29" width="71" height="32" />
      <text x="85" y="46" font-size="36">12:00</text>
      <circle v-for="i in 3" :key="i" :cx="312 + i * 24" cy="45" r="6" :fill="i === 2 ? 'currentColor' : '#555'" />
      <rect x="625" y="37" width="39" height="16" fill="#aaa" />
      <text x="34" y="120" font-size="45">CO₂</text>
      <text x="26" y="245" font-size="207" fill="none" stroke="currentColor" stroke-width="3">761</text>
      <text x="385" y="292" font-size="42" fill="#aaa">ppm</text>
      <text x="34" y="360" font-size="39">{{ reading.normal }}</text>
      <image :href="history" x="606" y="122" width="80" height="80" />
      <image :href="enter" x="675" y="279" width="15" height="26" />
      <text x="538" y="292" font-size="37">{{ copy.screen.score }} 85</text>
      <path d="M34 398H686 M34 548H342 M378 548H686 M34 694H342 M378 694H686" />
    </g>
    <g v-for="([label, value, unit], i) in metrics" :key="label"
      :transform="'translate(' + (34 + i % 2 * (stock ? 354 : 344)) + ' ' + (448 + Math.floor(i / 2) * (stock ? 154 : 146)) + ')'">
      <text font-size="37" :fill="stock ? 'currentColor' : '#aaa'">{{ label }}</text>
      <text y="61" :font-size="stock ? 71 : 65">{{ value }}<tspan dx="13" dy="7" font-size="34" fill="#bbb">{{ unit }}</tspan></text>
    </g>
  </svg>
</template>

<style scoped>
path { fill: none; stroke: #aaa; stroke-width: 3; }
</style>
