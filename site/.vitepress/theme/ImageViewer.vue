<script setup lang="ts">
import { useData } from 'vitepress'
import { computed, onMounted, onUnmounted, shallowRef, watch } from 'vue'

const { localeIndex, page } = useData()
const ru = computed(() => localeIndex.value === 'ru')
const viewer = shallowRef<HTMLDialogElement>()
const slides = shallowRef<{ src: string, alt: string }[]>([])
const index = shallowRef(0)
const current = computed(() => slides.value[index.value])

function open(event: MouseEvent) {
  if (event.defaultPrevented || event.button !== 0 || event.ctrlKey || event.metaKey ||
    event.shiftKey || event.altKey || !(event.target instanceof Element)) return

  const link = event.target.closest<HTMLAnchorElement>('.vp-doc .screens a[href]')
  const group = link?.closest('.screens')
  if (!link || !group || !viewer.value?.showModal) return

  // Keep keyboard activation and ordinary image links working without JavaScript.
  const images = Array.from(group.querySelectorAll<HTMLImageElement>('a[href] > img'))
  const selected = images.findIndex(image => image.parentElement === link)
  if (selected < 0) return
  event.preventDefault()
  link.focus({ preventScroll: true })
  slides.value = images.map(image => ({ src: image.src, alt: image.alt }))
  index.value = selected
  viewer.value.showModal()
}

function step(delta: number) {
  const size = slides.value.length
  if (size > 1) index.value = (index.value + delta + size) % size
}

let touch: Touch | undefined
function swipe(event: TouchEvent) {
  const start = touch
  touch = undefined
  if (!start || event.touches.length || window.visualViewport?.scale !== 1) return
  const end = event.changedTouches[0]
  const dx = end.clientX - start.clientX
  if (Math.abs(dx) > 44 && Math.abs(dx) > 1.5 * Math.abs(end.clientY - start.clientY)) {
    step(dx < 0 ? 1 : -1)
  }
}

onMounted(() => document.addEventListener('click', open))
onUnmounted(() => document.removeEventListener('click', open))
watch(() => page.value.relativePath, () => viewer.value?.close())
</script>

<template>
  <dialog ref="viewer" class="screen-viewer"
    :aria-label="ru ? 'Просмотр изображений' : 'Image viewer'"
    @click.self="viewer?.close()" @close="slides = []"
    @keydown.left.prevent="step(-1)" @keydown.right.prevent="step(1)"
    @touchstart.passive="touch = $event.touches.length === 1 ? $event.touches[0] : undefined"
    @touchend.passive="swipe" @touchcancel="touch = undefined">
    <button type="button" class="close" autofocus :aria-label="ru ? 'Закрыть' : 'Close'" @click="viewer?.close()">
      <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 4l16 16M20 4 4 20" /></svg>
    </button>
    <img v-if="current" :key="current.src" :src="current.src" :alt="current.alt" draggable="false">
    <template v-if="slides.length > 1">
      <button type="button" class="prev" :aria-label="ru ? 'Предыдущее изображение' : 'Previous image'" @click="step(-1)">
        <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M22 12H2m9-9-9 9 9 9" /></svg>
      </button>
      <span role="status" aria-atomic="true">{{ index + 1 }} / {{ slides.length }}</span>
      <button type="button" class="next" :aria-label="ru ? 'Следующее изображение' : 'Next image'" @click="step(1)">
        <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M2 12h20m-9-9 9 9-9 9" /></svg>
      </button>
    </template>
  </dialog>
</template>

<style scoped>
.screen-viewer {
  position: fixed;
  inset: 0;
  width: 100%;
  height: 100%;
  max-width: none;
  max-height: none;
  margin: 0;
  padding: 0;
  border: 0;
  color: var(--vp-c-text-1);
  background: transparent;
  overscroll-behavior: contain;
  touch-action: pinch-zoom;
}
.screen-viewer[open] { display: grid; place-items: center; }
.screen-viewer::backdrop { background: transparent; }
:global(html:has(.screen-viewer[open])) { overflow: hidden; }
:global(.Layout:has(.screen-viewer[open])) { opacity: 0; }
img {
  max-width: calc(100vw - 160px);
  max-height: calc(100dvh - 104px);
  width: auto;
  height: auto;
  object-fit: contain;
}
button {
  position: absolute;
  display: grid;
  place-items: center;
  width: 48px;
  height: 48px;
  color: inherit;
}
button:hover { color: var(--vp-c-brand-1); }
button:active svg { transform: scale(.9); }
svg { width: 28px; height: 28px; fill: none; stroke: currentColor; stroke-width: 1.5; }
.close { top: max(12px, env(safe-area-inset-top)); right: max(20px, env(safe-area-inset-right)); }
.prev, .next { top: calc(50% - 24px); }
.prev { left: max(20px, env(safe-area-inset-left)); }
.next { right: max(20px, env(safe-area-inset-right)); }
span {
  position: absolute;
  bottom: max(14px, env(safe-area-inset-bottom));
  font: 400 16px/24px var(--manual-display);
  font-variant-numeric: tabular-nums;
  pointer-events: none;
}
@media (max-width: 720px) {
  .screen-viewer { --bottom: max(12px, env(safe-area-inset-bottom)); }
  img { max-width: calc(100vw - 24px); max-height: calc(100dvh - 144px); }
  .prev, .next { top: auto; bottom: var(--bottom); }
  .prev { left: calc(50% - 112px); }
  .next { right: calc(50% - 112px); }
  span { bottom: calc(var(--bottom) + 12px); }
}
@media (prefers-reduced-motion: no-preference) {
  img { animation: reveal .16s ease-out; }
  svg { transition: transform .12s ease-out; }
  @keyframes reveal { from { opacity: .45; transform: scale(.99); } }
}
</style>
