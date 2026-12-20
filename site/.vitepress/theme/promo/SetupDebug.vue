<script setup lang="ts">
import { onMounted, onUnmounted, shallowRef } from 'vue'
import back from '@panel/assets/back.svg'
import battery from '@panel/assets/battery-frame.svg'
import wifi from '@panel/assets/quick-wifi.svg'
import brightness from '@panel/assets/quick-brightness.svg'
import settings from '@panel/assets/quick-settings.svg'
// Keep the stock menus in English regardless of the website language.
import copy from '../locales/en/setup'

const props = defineProps<{ action: number }>()
const taps = shallowRef(1)
let timer: number
onMounted(() => {
  if (props.action !== 2) return
  if (matchMedia('(prefers-reduced-motion: reduce)').matches) taps.value = 7
  else timer = window.setInterval(() => {
    if (++taps.value === 7) clearInterval(timer)
  }, 420)
})
onUnmounted(() => clearInterval(timer))
</script>

<template>
  <svg font-size="40" fill="#aaa">
    <g v-if="action === 0">
      <text x="36" y="52" font-size="36">10:24</text>
      <image :href="battery" x="586" y="33" width="93" height="42" />
      <rect x="595" y="41" width="52" height="26" rx="4" />
      <image :href="wifi" x="124" y="327" width="78" height="58" />
      <image :href="brightness" x="326" y="316" width="80" height="80" />
      <circle cx="561.5" cy="356" r="64" fill="#eee" />
      <image :href="settings" x="529" y="319" width="65" height="74" style="filter: invert(1)" />
      <circle class="touch gear" cx="561.5" cy="356" r="68" />
    </g>
    <g v-else>
      <image :href="back" x="24" y="36" width="78" height="78" />
      <text x="360" y="78" fill="#eee" text-anchor="middle" font-size="50">
        {{ [copy.screen.menu, copy.screen.about, copy.screen.developer][action - 1] }}
      </text>
      <g v-if="action === 1">
        <g v-for="(item, i) in copy.screen.items" :key="item"
          :transform="'translate(' + (17 + 352 * (i % 2)) + ' ' + (193 + 123 * Math.floor(i / 2)) + ')'">
          <rect width="334" height="105" rx="18" :fill="item === copy.screen.about ? '#eee' : '#252525'" />
          <text x="167" y="55" font-size="37" text-anchor="middle" :fill="item === copy.screen.about ? '#111' : '#aaa'">{{ item }}</text>
        </g>
        <circle class="touch" cx="666" cy="491" r="15" />
      </g>
      <g v-else-if="action === 2">
        <rect x="27" y="159" width="666" height="119" rx="18" fill="#eee" />
        <text x="52" y="221" font-size="36" fill="#111">{{ copy.screen.name }}</text>
        <text x="246" y="221" font-size="36" fill="#111">Qingping Air Monitor</text>
        <text x="52" y="346">{{ copy.model }}</text>
        <text x="286" y="346">CGS1</text>
        <path d="M52 401H668 M52 511H668" stroke="#454545" stroke-width="3" />
        <text x="52" y="456">{{ copy.firmware }}</text>
        <text x="286" y="456">4.1.8_0287</text>
        <g :key="taps">
          <text class="count" x="360" y="610" text-anchor="middle" fill="#eee" font-size="100">×{{ taps }}</text>
          <circle class="touch" cx="650" cy="218" r="15" />
        </g>
      </g>
      <g v-else>
        <g v-for="(label, i) in ['Enable Debug Mode', 'Adbd Debugging', 'Serial Port Debugging']" :key="label"
          :transform="'translate(0 ' + (235 + 125 * i) + ')'">
          <rect v-if="i === 1" x="24" y="-58" width="672" height="116" rx="18" fill="#eee" />
          <text x="49" y="3" font-size="42" :fill="i === 1 ? '#111' : '#aaa'">{{ label }}</text>
          <rect x="553" y="-33" width="118" height="66" rx="33" :fill="i === 1 ? '#111' : '#444'" />
          <circle :cx="i === 1 ? 638 : 586" :class="{ toggle: i === 1 }" r="25" :fill="i === 1 ? '#eee' : '#aaa'" />
        </g>
        <circle class="touch" cx="638" cy="360" r="38" />
      </g>
    </g>
  </svg>
</template>

<style scoped>
.touch { fill: none; stroke: #111; stroke-width: 5; opacity: 0; transform-box: fill-box; transform-origin: center; }
.touch.gear { stroke: #eee; }
@media (prefers-reduced-motion: no-preference) {
  .touch { animation: tap .42s ease-out; }
  .count { transform-origin: 360px 610px; animation: count .32s ease-out; }
  .toggle { animation: toggle .28s ease-out; }
  @keyframes tap { from { opacity: 1; } to { transform: scale(1.7); opacity: 0; } }
  @keyframes count { from { transform: scale(1.12); } }
  @keyframes toggle { from { transform: translateX(-52px); } }
}
</style>
