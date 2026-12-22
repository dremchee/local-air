<script setup lang="ts">
import { useDocsCopy } from './locales/docs'
import { withBase } from 'vitepress'
import { computed, onMounted, onUnmounted, shallowRef } from 'vue'

const props = defineProps<{
  clip: 'cards' | 'history' | 'explain' | 'swipe' | 'flip' | 'effects' | 'sdk-reload'
  caption: string
}>()
const posters = {
  cards: 'indoor',
  history: 'co2-24h',
  explain: 'picked',
  swipe: 'swipe',
  flip: 'flip',
  effects: 'menu',
  'sdk-reload': 'sdk-reload',
}
const height = props.clip === 'sdk-reload' ? 567 : 720
const copy = useDocsCopy()
const effects = ['slide', 'cover', 'parallax'] as const
type Effect = (typeof effects)[number]
const selected = shallowRef<Effect>('slide')
const frame = shallowRef<HTMLImageElement>()
const visible = shallowRef(false)
const enabled = shallowRef(false)
const playing = computed(() => visible.value && enabled.value)
const source = computed(() => props.clip === 'effects' ? selected.value : props.clip)

const gif = computed(() => withBase('/screens/cgs1-' + source.value + '.gif'))
const poster = computed(() => withBase('/screens/cgs1-' + posters[props.clip] + '.png'))
let observer: IntersectionObserver | undefined
let motion: MediaQueryList

function motionChanged() {
  enabled.value = !motion.matches
}

onMounted(() => {
  motion = window.matchMedia('(prefers-reduced-motion: reduce)')
  motionChanged()
  motion.addEventListener('change', motionChanged)
  observer = new IntersectionObserver(([entry]) => {
    visible.value = entry.isIntersecting
  })
  if (frame.value) observer.observe(frame.value)
})

onUnmounted(() => {
  observer?.disconnect()
  motion.removeEventListener('change', motionChanged)
})

function play(effect: Effect) {
  selected.value = effect
  enabled.value = true
}
</script>

<template>
  <figure>
    <a :href="playing ? gif : poster" target="_blank" rel="noopener">
      <img ref="frame" :src="playing ? gif : poster" :alt="caption" width="720" :height="height" loading="lazy">
    </a>
    <div v-if="clip === 'effects'" role="group" :aria-label="copy.clip.transitions">
      <button v-for="id in effects" :key="id" type="button"
        :aria-pressed="selected === id" @click="play(id)">
        {{ copy.clip[id] }}
      </button>
    </div>
    <div class="actions">
      <button type="button" @click="enabled = !enabled">
        <span aria-hidden="true">{{ enabled ? '■' : '▶' }}</span>
        {{ enabled ? copy.clip.stop : copy.clip.play }}
      </button>
      <a :href="gif" download>{{ copy.clip.download }}</a>
      <a :href="withBase('/screens/cgs1-' + source + '.mp4')" target="_blank" rel="noopener">MP4</a>
    </div>
    <figcaption>{{ caption }}</figcaption>
  </figure>
</template>

<style scoped>
figure { margin: 0; min-width: 0; }
img { height: auto; background: #101225; }
.actions { display: flex; align-items: center; flex-wrap: wrap; gap: 0 14px; font-size: 14px; }
.actions a { padding: 8px 0; }
.actions button { flex: none; padding: 0; margin-right: auto; }
.actions span { display: inline-block; width: 14px; font-size: 11px; }
[role="group"] { display: flex; gap: 4px; margin-top: 10px; border-bottom: 1px solid var(--vp-c-divider); }
button { flex: 1; padding: 6px; color: var(--vp-c-text-2); font-size: 14px; font-weight: 600; min-height: 40px; }
button:hover { color: var(--vp-c-brand-1); }
button[aria-pressed="true"] { color: var(--vp-c-brand-1); box-shadow: inset 0 -2px currentColor; }
button:focus-visible { outline: 2px solid var(--vp-c-brand-1); outline-offset: 1px; }
</style>
