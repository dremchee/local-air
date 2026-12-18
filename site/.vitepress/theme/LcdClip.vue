<script setup lang="ts">
import { useData, withBase } from 'vitepress'
import { computed, nextTick, shallowRef } from 'vue'

const props = defineProps<{
  clip: 'cards' | 'history' | 'explain' | 'swipe' | 'flip' | 'effects'
  caption: string
}>()
const posters = {
  cards: 'indoor',
  history: 'co2-24h',
  explain: 'picked',
  swipe: 'swipe',
  flip: 'flip',
  effects: 'menu',
}
const { localeIndex } = useData()
const ru = computed(() => localeIndex.value === 'ru')
const effects = [
  ['slide', 'Slide', 'Сдвиг'],
  ['cover', 'Cover', 'Наплыв'],
  ['parallax', 'Parallax', 'Параллакс'],
] as const
type Effect = (typeof effects)[number][0]
const selected = shallowRef<Effect>('slide')
const player = shallowRef<HTMLVideoElement>()
const source = computed(() => props.clip === 'effects' ? selected.value : props.clip)

async function play(effect: Effect) {
  selected.value = effect
  await nextTick()
  const video = player.value
  if (!video) return
  video.currentTime = 0
  // A subsequent selection may replace the source before playback starts.
  try {
    await video.play()
  } catch (error) {
    if (error instanceof DOMException && error.name === 'AbortError') return
    // Keep native controls available when the browser requires another tap.
    if (error instanceof DOMException && error.name === 'NotAllowedError') return
    throw error
  }
}
</script>

<template>
  <figure>
    <video ref="player" :key="source" :aria-label="caption" controls playsinline muted preload="none"
      :poster="withBase('/screens/cgs1-' + posters[clip] + '.png')"
      :src="withBase('/screens/cgs1-' + source + '.mp4')" />
    <div v-if="clip === 'effects'" role="group" :aria-label="ru ? 'Переходы' : 'Page transitions'">
      <button v-for="[id, en, translation] in effects" :key="id" type="button"
        :aria-pressed="selected === id" @click="play(id)">
        {{ ru ? translation : en }}
      </button>
    </div>
    <figcaption>{{ caption }}</figcaption>
  </figure>
</template>

<style scoped>
figure { margin: 0; min-width: 0; }
video { display: block; width: 100%; aspect-ratio: 1; border-radius: 12px; background: #101225; }
[role="group"] { display: flex; gap: 4px; padding: 4px; margin-top: 10px; background: var(--vp-c-default-soft); border-radius: 12px; }
button { flex: 1; padding: 6px; border-radius: 9px; font-size: 14px; font-weight: 600; min-height: 40px; }
button:hover { color: var(--vp-c-brand-1); }
button[aria-pressed="true"] { color: white; background: var(--vp-button-brand-bg); }
button:focus-visible { outline: 2px solid var(--vp-c-brand-1); outline-offset: 1px; }
</style>
