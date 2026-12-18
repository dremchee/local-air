<script setup lang="ts">
import { useData } from 'vitepress'
import { computed, nextTick, onMounted, onUnmounted, shallowRef, watch } from 'vue'

const { localeIndex, page } = useData()
const ru = computed(() => localeIndex.value === 'ru')
const viewer = shallowRef<HTMLDialogElement>()
const photo = shallowRef<HTMLImageElement>()
const slides = shallowRef<HTMLImageElement[]>([])
const closing = shallowRef(false)
const strip = shallowRef<HTMLDivElement>()
const neighbor = shallowRef<{ image: HTMLImageElement, side: number }>()
const index = shallowRef(0)
const current = computed(() => slides.value[index.value])

let zoom: Animation | undefined
let slide: Animation | undefined
let touch: Touch | undefined

function canAnimate() {
  return !window.matchMedia('(prefers-reduced-motion: reduce)').matches
}

function stopSlide() {
  if (!slide) return
  slide.onfinish = null
  slide.cancel()
  slide = undefined
}

function clearSlide() {
  stopSlide()
  neighbor.value = undefined
  if (strip.value) strip.value.style.transform = ''
  touch = undefined
}

function reset() {
  zoom?.cancel()
  zoom = undefined
  current.value?.removeAttribute('data-zoom-source')
  slides.value = []
  closing.value = false
  clearSlide()
}

// Invert the full-size image's layout so it starts exactly over the thumbnail.
// Measure again on exit: the user may have changed slides or rotated the phone.
function animateZoom(returning: boolean) {
  const image = photo.value
  const thumbnail = current.value
  if (!image || !thumbnail?.isConnected || !image.animate || !canAnimate()) return

  const small = thumbnail.getBoundingClientRect()
  // Capture a partially opened image before cancelling an interrupted zoom.
  const start = returning ? image.getBoundingClientRect() : small
  zoom?.cancel()
  if (returning) clearSlide()
  const full = image.getBoundingClientRect()
  if (!full.width || !full.height || !small.width || !small.height) return

  function frame(rect: DOMRect) {
    const x = rect.left - full.left
    const y = rect.top - full.top
    const scaleX = rect.width / full.width
    const scaleY = rect.height / full.height
    return { transform: `translate(${x}px, ${y}px) scale(${scaleX}, ${scaleY})` }
  }

  thumbnail.setAttribute('data-zoom-source', '')
  zoom = image.animate([frame(start), frame(returning ? small : full)], {
    duration: returning ? 240 : 320,
    easing: returning ? 'cubic-bezier(.4, 0, .2, 1)' : 'cubic-bezier(.2, .75, .2, 1)',
    fill: returning ? 'forwards' : 'none',
  })
  return zoom
}

function close() {
  if (closing.value) return
  closing.value = true
  const animation = animateZoom(true)
  if (animation) animation.onfinish = () => viewer.value?.close()
  else viewer.value?.close()
}

async function open(event: MouseEvent) {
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
  slides.value = images
  index.value = selected
  viewer.value.showModal()
  await nextTick()
  if (viewer.value?.open && !closing.value) animateZoom(false)
}

function adjacent(delta: number) {
  const size = slides.value.length
  return (index.value + delta + size) % size
}

// Both images occupy the same grid cell, one strip width apart. Move them
// together so their spacing stays constant even when their aspect ratios differ.
function settle(from: string, duration: number) {
  const el = strip.value
  if (!el?.animate || !canAnimate()) return clearSlide()
  el.style.transform = ''
  slide = el.animate(
    [{ transform: from }, { transform: 'translateX(0)' }],
    { duration, easing: 'cubic-bezier(.22, .75, .25, 1)' },
  )
  slide.onfinish = clearSlide
}

function step(delta: number, direction = delta) {
  if (slides.value.length < 2 || closing.value) return
  // Finish the current movement before advancing again in the same direction.
  if (slide && neighbor.value?.side === direction) {
    slide.playbackRate = 2
    slide.onfinish = () => {
      clearSlide()
      step(delta, direction)
    }
    return
  }
  const previous = current.value
  const next = adjacent(delta)
  // A swipe or a quick reversal may have already moved the incoming slide.
  const incoming = neighbor.value?.side === -direction && neighbor.value.image === slides.value[next]
  const offset = incoming && strip.value
    ? strip.value.getBoundingClientRect().left - strip.value.parentElement!.getBoundingClientRect().left
    : 0
  clearSlide()
  zoom?.cancel()
  previous.removeAttribute('data-zoom-source')
  index.value = next
  neighbor.value = { image: previous, side: direction }
  settle(`translateX(calc(${-direction * 100}% + ${offset}px))`, offset ? 220 : 300)
}

function cancelSwipe() {
  touch = undefined
  if (!slide && strip.value?.style.transform) settle(strip.value.style.transform, 180)
}

function startSwipe(event: TouchEvent) {
  if (event.touches.length !== 1) return cancelSwipe()
  if (!closing.value && slides.value.length > 1 && !(event.target instanceof Element && event.target.closest('button'))) {
    touch = event.touches[0]
  }
}

function swipe(event: TouchEvent) {
  const start = touch
  if (!start || !strip.value || closing.value) return
  if (event.touches.length > 1 || (window.visualViewport?.scale ?? 1) !== 1) return cancelSwipe()
  const point = event.changedTouches[0]
  const dx = point.clientX - start.clientX
  const dy = point.clientY - start.clientY
  const horizontal = Math.abs(dx) > Math.abs(dy) * 1.5
  const direction = dx < 0 ? -1 : 1
  if (event.type === 'touchend') {
    if (horizontal && Math.abs(dx) > 44) step(-direction, direction)
    else cancelSwipe()
    return
  }
  if (!canAnimate() || (!strip.value.style.transform && (!horizontal || Math.abs(dx) < 5))) return
  zoom?.cancel()
  stopSlide()
  const width = strip.value.offsetWidth
  const distance = Math.max(-width, Math.min(width, dx))
  neighbor.value = { image: slides.value[adjacent(-direction)], side: -direction }
  strip.value.style.transform = `translateX(${distance}px)`
}

onMounted(() => document.addEventListener('click', open))
onUnmounted(() => {
  document.removeEventListener('click', open)
  reset()
})
watch(() => page.value.relativePath, () => viewer.value?.close())
</script>

<template>
  <dialog ref="viewer" class="screen-viewer" :class="{ closing }"
    :aria-label="ru ? 'Просмотр изображений' : 'Image viewer'"
    @click.self="close" @cancel.prevent="close" @close="reset"
    @keydown.left.prevent="step(-1)" @keydown.right.prevent="step(1)"
    @touchstart.passive="startSwipe" @touchmove.passive="swipe"
    @touchend.passive="swipe" @touchcancel="cancelSwipe">
    <button type="button" class="close" autofocus :aria-label="ru ? 'Закрыть' : 'Close'" @click="close">
      <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 4l16 16M20 4 4 20" /></svg>
    </button>
    <div class="viewport" :class="{ moving: neighbor }">
      <div ref="strip" class="strip">
        <div v-if="current" class="slot">
          <img ref="photo" :key="current.src" :src="current.src" :alt="current.alt" draggable="false">
        </div>
        <div v-if="neighbor" class="slot" aria-hidden="true"
          :style="{ transform: `translateX(${neighbor.side * 100}%)` }">
          <img :src="neighbor.image.src" alt="" draggable="false">
        </div>
      </div>
    </div>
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
:global(.Layout:has(.screen-viewer[open]:not(.closing))) { opacity: 0; }
:global(.Layout:has(.screen-viewer[open]) [data-zoom-source]) { visibility: hidden; }
.closing :is(button, span) { opacity: 0; }
.viewport { pointer-events: none; }
.viewport.moving { overflow: clip; }
.strip, .slot { display: grid; }
.slot { grid-area: 1 / 1; place-items: center; padding-inline: 8px; }
img {
  pointer-events: auto;
  max-width: calc(100vw - 160px);
  max-height: calc(100dvh - 104px);
  width: auto;
  height: auto;
  object-fit: contain;
  transform-origin: top left;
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
  :global(.Layout:has(.screen-viewer[open])) { transition: opacity .22s ease; }
  button, span { transition: opacity .12s ease-out; }
  .screen-viewer:not(.closing) :is(button, span) { transition-delay: .12s; }
  @starting-style {
    .screen-viewer[open] :is(button, span) { opacity: 0; }
  }
  svg { transition: transform .12s ease-out; }
}
</style>
