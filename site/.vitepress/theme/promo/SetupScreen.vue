<script setup lang="ts">
import back from '@panel/assets/back.svg'
import { computed, onMounted, onUnmounted, shallowRef } from 'vue'
import installIcon from '@panel/assets/dialog-install.svg'
import successIcon from '@panel/assets/dialog-success.svg'
import enter from '@panel/assets/enter.svg'
import copy from '../locales/en/setup'
import { letters } from './setup-display'
import SetupDebug from './SetupDebug.vue'
import SetupReadings from './SetupReadings.vue'

const props = defineProps<{
  face: 'model' | 'debug' | 'usb' | 'black' | 'launch' | 'restart' | 'home' | 'confirm'
  action: number
  onDevice: boolean
}>()
const labels = copy.confirmation
const phase = shallowRef<'shutdown' | 'black' | 'logo' | 'home' | 'offer' | 'confirm' | 'installing' | 'done'>('home')
const ask = computed(() => phase.value === 'confirm')
const done = computed(() => phase.value === 'done')
const dialog = computed(() => {
  if (ask.value) return { title: labels.ask, lines: labels.check, icon: installIcon, primary: labels.install, secondary: labels.restore }
  if (done.value) return { title: labels.finished, lines: labels.ready, icon: successIcon, primary: labels.restart }
  return { title: copy.steps.ready, lines: labels.pending, icon: installIcon }
})
let timer: number

// The parent keys the screen by step and replay. No timers survive a step change.
onMounted(() => {
  const reduce = matchMedia('(prefers-reduced-motion: reduce)').matches
  type Frame = [typeof phase.value, number?]
  function play(frames: Frame[], loop = false) {
    let index = 0
    function advance() {
      const [next, delay] = frames[index]
      phase.value = next
      index = (index + 1) % frames.length
      if (delay && (index || loop)) timer = window.setTimeout(advance, delay)
    }
    advance()
  }
  if (props.face === 'confirm') {
    play([
      ['confirm', 3000], ['installing', 1500], ['done', 3000],
      ['black', 1000], ['logo', 2300], ['home', 2800],
    ], !reduce)
  } else if (props.face === 'launch' || props.face === 'restart') {
    const restart = props.face === 'restart'
    const frames: Frame[] = restart ? [['shutdown', 320], ['black', 700]] : []
    frames.push(['logo', reduce ? 1000 : 3000], [restart && props.onDevice ? 'offer' : 'home'])
    play(frames)
  }
})
onUnmounted(() => clearTimeout(timer))
</script>

<template>
  <svg class="screen" lang="en" viewBox="0 0 720 720" fill="currentColor" dominant-baseline="central"
    stroke-linejoin="round" stroke-linecap="round">
    <rect x="2" y="2" width="716" height="716" fill="#0d0d0d" stroke="#888" stroke-width="4" />
    <SetupReadings v-if="face === 'model'" stock />
    <SetupDebug v-else-if="face === 'debug'" :action="action" />
    <g v-else-if="face !== 'black' && face !== 'usb' && phase !== 'black'">
      <g v-if="phase === 'logo'" transform="translate(255 330) scale(.52)" fill="white" class="brand">
        <path v-for="letter in letters" :key="letter.d" :d="letter.d" :style="{ '--shift': letter.shift }" />
      </g>
      <g v-else-if="phase === 'home' || phase === 'offer' || phase === 'shutdown'" class="readings" :class="{ shutdown: phase === 'shutdown' }">
        <SetupReadings :stock="false" />
        <g v-if="phase === 'offer'">
          <defs>
            <linearGradient id="setup-shade" x2="0" y2="100%">
              <stop stop-color="#0d0d0d" stop-opacity="0" />
              <stop offset="25%" stop-color="#0d0d0d" stop-opacity=".75" />
              <stop offset="100%" stop-color="#0d0d0d" stop-opacity=".94" />
            </linearGradient>
          </defs>
          <rect x="4" y="562" width="712" height="154" fill="url(#setup-shade)" />
          <rect x="30" y="600" width="660" height="90" rx="18" fill="#eee" />
          <g fill="#111">
            <text x="94" y="646" font-size="42">{{ copy.steps.ready }}</text>
            <image :href="enter" x="642" y="630" width="17" height="30" style="filter: invert(1)" />
            <circle class="dot" cx="66" cy="645" r="9" />
          </g>
        </g>
      </g>
      <g v-else text-anchor="middle" :key="phase">
        <image v-if="ask" :href="back" x="24" y="36" width="78" height="78" />
        <text x="360" y="78" font-size="50" fill="#eee">{{ dialog.title }}</text>
        <g :transform="dialog.secondary ? 'translate(360 225)' : 'translate(360 298)'">
          <image :href="dialog.icon" x="-54" y="-54" width="108" height="108" />
          <text v-for="(line, i) in dialog.lines" :key="line" :y="103 + i * 49" fill="#aaa" font-size="38">{{ line }}</text>
        </g>
        <g v-if="dialog.secondary">
          <rect x="30" y="600" width="660" height="90" rx="18" fill="#252525" />
          <text x="360" y="645" font-size="38" fill="#aaa">{{ dialog.secondary }}</text>
        </g>
        <g v-if="dialog.primary" :transform="dialog.secondary ? 'translate(0 539)' : 'translate(0 645)'">
          <rect x="30" y="-45" width="660" height="90" rx="18" fill="#eee" />
          <text x="360" font-size="42" fill="#111">{{ dialog.primary }}</text>
        </g>
      </g>
      <g v-if="dialog.primary || phase === 'offer'" :key="'tap-' + phase"
        :transform="dialog.secondary ? 'translate(576 539)' : 'translate(576 645)'"
        :class="['tap', phase]" color="#111">
        <circle r="11" fill="currentColor" />
        <circle r="32" fill="none" stroke="currentColor" stroke-width="5" />
      </g>
    </g>
  </svg>
</template>

<style scoped>
.screen { display: block; width: 100%; height: 100%; color: #ececec; font: 400 40px/1 Arial, sans-serif; letter-spacing: 0; }
@media (prefers-reduced-motion: no-preference) {
  .brand, .readings { animation: fade .28s ease-out backwards; }
  .shutdown { animation: fade .32s ease-in reverse both; }
  .brand path { animation: spread 1.04s cubic-bezier(.38, 0, .14, 1) .64s both; }
  .dot { animation: blink 1.8s ease-in-out infinite; }
  .tap { animation: tap 1s linear 2s both; }
  .tap.offer { animation: offer 3.6s linear infinite; }
  .tap circle + circle { animation: grow 1s ease-out 2s both; }
  .offer circle + circle { animation: grow-offer 3.6s ease-out infinite; }
  @keyframes fade { from { opacity: 0; } }
  @keyframes spread { from { transform: translateX(0); } to { transform: translateX(var(--shift)); } }
  @keyframes blink { 50% { opacity: .3; } }
  @keyframes tap { 0%, 100% { opacity: 0; } 8%, 55% { opacity: 1; } }
  @keyframes offer { 0%, 72%, 100% { opacity: 0; } 75%, 87% { opacity: 1; } }
  @keyframes grow { from { r: 20px; } to { r: 42px; } }
  @keyframes grow-offer { 0%, 72% { r: 20px; } 100% { r: 42px; } }
}
</style>
