<script setup lang="ts">
import { onMounted, onUnmounted, ref, watch } from 'vue'
import { withBase } from 'vitepress'
import type { ClockFace } from './display'
import ModelLoader from './ModelLoader.vue'
import { hardwareFacts } from './facts'
import { createCallouts } from './callouts'
import drawing from '@assets/plates/cgs1.png'
import { usePromo } from './usePromo'

const props = defineProps<{ face: ClockFace, brightness: number }>()
const { text } = usePromo()
const failed = ref(false)
const canvas = ref<HTMLCanvasElement>()
const ready = ref(false)
let disposed = false
let cleanup: (() => void) | undefined

// Distances in viewport heights. The final 1.32 screens replay the original assembly.
const pullBack = .48
const separate = 1.06
const hold = .18
const orbitLength = 2.85
const orbitStart = pullBack + separate + hold
const assemble = 1.32
const returnAt = orbitStart + orbitLength + hold
const intro = returnAt + assemble - .19
const stride = 1.28
const clamp = (x: number) => Math.max(0, Math.min(1, x))
const ease = (x: number) => x * x * (3 - 2 * x)

onMounted(async () => {
  const el = canvas.value!
  const track = el.closest<HTMLElement>('.assembly-track')!
  const slots = track.getElementsByClassName('scene-slot') as HTMLCollectionOf<HTMLElement>
  const reduce = matchMedia('(prefers-reduced-motion: reduce)')
  const short = matchMedia('(max-height: 550px)')
  let model
  try {
    const { createAssembly } = await import('./assembly')
    if (disposed) return
    model = await createAssembly(el, withBase('/promo/assembly.glb'))
  } catch {
    failed.value = true
    return
  }
  if (disposed) return model.dispose()

  const scene = model
  const stage = el.closest<HTMLElement>('.fixed-stage')!
  const directory = track.querySelector<HTMLElement>('.directory')!
  const callouts = createCallouts(stage, el, scene, hardwareFacts)
  let coverDrop = 0
  let frame = 0
  let lastTime = 0
  let position = 0
  let start = 0
  let screen = 1
  let travel = 0
  let animated = false

  // The pinned stage and every label share one scroll position. The browser
  // handles the actual scroll, so keyboard navigation and anchors stay native.
  function paint(time: number) {
    frame = 0
    const target = Math.min(travel, Math.max(0, window.scrollY - start))
    const delta = target - position
    const elapsed = lastTime ? Math.min(time - lastTime, 48) : 16
    const snap = !animated || Math.abs(delta) < .35 || Math.abs(delta) > 1.8 * screen
    position = snap ? target : position + delta * (1 - Math.exp(-elapsed / 88))
    lastTime = snap ? 0 : time

    const first = animated ? intro : 0
    const interval = animated ? stride : 1
    const offset = position / screen
    let chapter = 0
    for (let i = 0; i < slots.length; i++) {
      const enter = i ? clamp(first + interval * i - offset) : 0
      const leave = i === slots.length - 1 ? 0 : clamp(offset - first - interval * i - (interval - 1))
      if (i) chapter += 1 - enter
      if (!animated) continue

      const slot = slots[i]
      const shift = enter - leave
      const active = Math.abs(shift) < .5
      slot.toggleAttribute('inert', !active)
      if (!active) continue
      const strength = ease(clamp((.5 - Math.abs(shift)) / .44))
      slot.style.opacity = String(strength)
      slot.style.transform = 'translate3d(0,' + (shift * 7) + '%,0)'
      slot.style.setProperty('--reveal', String(strength))
    }
    // Move the monitor and its leaders together, easing back for the next chapter.
    stage.style.translate = '0 ' + coverDrop * (1 - ease(clamp(chapter))) + 'px'
    const progress = offset < returnAt
      ? 1 - clamp((offset - pullBack) / separate)
      : clamp((offset - returnAt) / assemble)
    const retreat = ease(clamp(offset / pullBack))
    const distance = (.012 - .052 * retreat) * (1 - ease(clamp((offset - pullBack) / separate)))
    const phase = clamp((offset - orbitStart) / orbitLength)
    // Equal angular speed through the middle, with a short ease at both ends.
    const ramp = .16
    const orbit = phase < ramp ? phase ** 2 / (2 * ramp)
      : phase > 1 - ramp ? 1 - ramp - (1 - phase) ** 2 / (2 * ramp)
      : phase - ramp / 2
    if (animated) {
      const focus = callouts.update(offset)
      scene.render(progress, chapter, distance, orbit / (1 - ramp), props, focus)
      callouts.paint()
    } else {
      // Keep a static pose at each stop, clearing the drawing as text passes.
      el.style.opacity = String(1 - ease(clamp((Math.abs(chapter - Math.round(chapter)) - .07) / .17)))
      scene.render(1, Math.max(1, Math.round(chapter)), 0, 0, props)
    }
    if (!ready.value) ready.value = true
    if (!snap) schedule()
  }
  function schedule() {
    if (!frame) frame = requestAnimationFrame(paint)
  }
  // A pinned stage taller than the viewport would hide the bottom links.
  const canPin = () => !reduce.matches && !short.matches && screen <= window.innerHeight + 1
  function checkViewport() {
    if (canPin() !== animated) measure()
  }
  function measure() {
    screen = slots[0].getBoundingClientRect().height
    animated = canPin()
    if (animated) el.style.removeProperty('opacity')
    track.classList.toggle('scripted', animated)
    track.style.setProperty('--travel', String(intro + stride * slots.length))
    if (!animated) {
      for (const slot of slots) {
        slot.removeAttribute('inert')
        slot.removeAttribute('style')
      }
    }
    const bounds = track.getBoundingClientRect()
    const canvasBottom = el.parentElement!.offsetTop + el.clientHeight / 2
    coverDrop = bounds.width > 760
      ? Math.max(0, Math.min(screen * .06, directory.offsetTop - canvasBottom))
      : 0
    start = bounds.top + window.scrollY
    travel = Math.max(0, bounds.height - screen)
    position = Math.min(travel, Math.max(0, -bounds.top))
    scene.resize()
    callouts.measure()
    schedule()
  }
  const stopPreview = watch(props, schedule)
  const resizer = new ResizeObserver(measure)
  function stop() {
    cancelAnimationFrame(frame)
    window.removeEventListener('scroll', schedule)
    window.removeEventListener('resize', checkViewport)
    reduce.removeEventListener('change', measure)
    short.removeEventListener('change', measure)
    el.removeEventListener('webglcontextlost', stop)
    stopPreview()
    resizer.disconnect()
    scene.dispose()
    stage.style.removeProperty('translate')
    failed.value = true
    ready.value = false
    track.classList.remove('scripted')
    for (const slot of slots) {
      slot.removeAttribute('inert')
      slot.removeAttribute('style')
    }
    cleanup = undefined
  }
  cleanup = stop
  resizer.observe(el)
  resizer.observe(directory)
  resizer.observe(track)
  window.addEventListener('scroll', schedule, { passive: true })
  window.addEventListener('resize', checkViewport)
  reduce.addEventListener('change', measure)
  short.addEventListener('change', measure)
  el.addEventListener('webglcontextlost', stop)
  // Loading the model expands the scroll track above the linked section.
  const target = document.getElementById(location.hash.slice(1))
  const visible = target?.getBoundingClientRect()
  measure()
  if (visible && visible.top < innerHeight && visible.bottom > 0) {
    target?.scrollIntoView({ behavior: 'instant' })
  }
})

onUnmounted(() => {
  disposed = true
  cleanup?.()
})
</script>

<template>
  <div class="fixed-stage">
    <div class="assembly" :class="{ ready }">
      <ModelLoader v-if="!ready && !failed" />
      <img v-if="failed" class="outline" :src="drawing" width="1316" height="1195" alt="Qingping CGS1">
      <canvas ref="canvas" role="img" :aria-hidden="!ready"
        :aria-label="text.model.description" />
    </div>
    <div v-for="note in hardwareFacts" :key="note.id" class="hardware-note" :class="note.side" hidden aria-hidden="true">
      <svg width="100%" height="100%" fill="none" stroke="currentColor">
        <path pathLength="1" stroke-dasharray="1" stroke-width="1" />
        <g>
          <circle r="5.5" fill="#0d0d0d" />
          <circle r="1.6" fill="currentColor" />
        </g>
      </svg>
      <p><strong>{{ text.features[note.id].title }}</strong>{{ text.features[note.id].detail }}</p>
    </div>
  </div>
</template>
