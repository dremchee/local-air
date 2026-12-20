<script setup lang="ts">
import { withBase } from 'vitepress'
import { computed, onMounted, onUnmounted, shallowRef, watch } from 'vue'
import { useCopy } from '../locales'
import en from '../locales/en/setup'
import ru from '../locales/ru/setup'
import SetupScreen from './SetupScreen.vue'

const props = defineProps<{ step: 'model' | 'debug' | 'usb' | 'launch' | 'restart' | 'home' | 'confirm', action: number, onDevice: boolean, canReplay: boolean }>()
const copy = useCopy(en, ru)
const replayLabel = computed(() => {
  if (props.step === 'confirm') return copy.value.confirmation.replay
  if (props.step === 'restart') return copy.value.replayRestart
  if (props.step === 'launch') return copy.value.replayLaunch
  return copy.value.replay
})
const canvas = shallowRef<HTMLCanvasElement>()
const lcd = shallowRef<HTMLElement>()
const ready = shallowRef(false)
const fallback = shallowRef(false)
const front = shallowRef(false)
const stock = shallowRef(true)
const pulse = shallowRef<{ left: string, top: string }>()
const replay = shallowRef(0)
const animated = shallowRef(false)
function repeat() {
  replay.value++
}
defineExpose({ repeat })
const localAir = computed(() => ['launch', 'restart', 'home', 'confirm'].includes(props.step))
const destination = () => props.step === 'model' ? 0 : props.step === 'usb' ? 2 : 1
const face = computed(() => {
  if (fallback.value) return props.step
  if (stock.value) return 'model'
  if (props.step === 'launch' && !front.value) return 'black'
  return props.step === 'model' || props.step === 'usb' ? 'debug' : props.step
})
const turnDuration = 920
let disposed = false
let cleanup: (() => void) | undefined

onMounted(async () => {
  const view = canvas.value!
  const screen = lcd.value!
  const reduce = matchMedia('(prefers-reduced-motion: reduce)')
  let scene
  try {
    const [{ createAssembly }, { createCable }] = await Promise.all([import('./assembly'), import('./setup-cable')])
    if (disposed) return
    scene = await createAssembly(view, withBase('/promo/assembly.glb'), createCable())
  } catch {
    if (!disposed) showFallback()
    return
  }
  if (disposed || fallback.value) return scene.dispose()
  const model = scene
  const socket = model.anchor('Contact')
  const motion = () => { animated.value = !reduce.matches }
  motion()
  reduce.addEventListener('change', motion)
  const outside = 84
  let gap = props.step === 'usb' || localAir.value ? 0 : outside
  let initialGap = gap
  let withdrawal = 0
  let repeating = false
  let position = destination()
  let frame = 0
  let from = position
  let started = 0
  let duration = 0

  function paint() {
    model.renderSetup(position, gap, screen)
    stock.value = position <= .45
    front.value = position === 1
    if (socket && position === 2 && gap === 0 && props.step === 'usb') {
      const point = socket.project()
      pulse.value = { left: (1 + point.x) * 50 + '%', top: (1 - point.y) * 50 + '%' }
    } else pulse.value = undefined
  }
  function tick(time: number) {
    const elapsed = Math.max(0, time - started)
    const turn = Math.max(0, elapsed - withdrawal)
    const t = reduce.matches || !duration ? 1 : Math.min(1, turn / duration)
    const ease = (ms: number, length: number) => {
      const x = reduce.matches ? 1 : Math.min(1, Math.max(0, ms / length))
      return x * x * (3 - 2 * x)
    }
    const cableTime = turn - duration
    if (props.step === 'usb') {
      // Approach, pause with a visible gap, then seat the plug.
      const start = repeating ? 0 : outside
      gap = start + (28 - start) * ease(cableTime, 530) - 28 * ease(cableTime - 1350, 720)
    } else if (localAir.value) {
      // The successful USB check leaves the cable connected through the turn.
      gap = 0
    } else {
      gap = initialGap + (outside - initialGap) * ease(elapsed, 420)
    }
    // Keep the current pose when the user reverses direction mid-turn.
    position = t === 1 ? destination() : from + (destination() - from) * t * t * (3 - 2 * t)
    paint()
    if (t < 1 || (props.step === 'usb' && !reduce.matches && cableTime < 2070)) {
      frame = requestAnimationFrame(tick)
    }
  }
  const stop = watch([() => props.step, () => props.action, replay], ([,, count], [,, previous]) => {
    repeating = count !== previous
    cancelAnimationFrame(frame)
    from = position
    initialGap = gap
    withdrawal = from === 2 && props.step === 'debug' && gap < outside ? 420 : 0
    started = performance.now()
    duration = from === destination() ? 0 : Math.max(from, destination()) > 1 ? turnDuration : 580
    tick(started)
  })
  function resize() {
    model.resize(2)
    paint()
  }
  const observer = new ResizeObserver(resize)
  observer.observe(view)
  resize()
  ready.value = true
  cleanup = () => {
    reduce.removeEventListener('change', motion)
    stop()
    observer.disconnect()
    cancelAnimationFrame(frame)
    model.dispose()
  }
})

// If WebGL is unavailable, keep the same live controls readable on their own.
function showFallback() {
  cleanup?.()
  ready.value = false
  fallback.value = true
  const screen = lcd.value!
  screen.style.visibility = 'visible'
  const resize = () => {
    screen.style.transform = 'scale(' + canvas.value!.clientWidth * .66 / 720 + ')'
  }
  const observer = new ResizeObserver(resize)
  observer.observe(canvas.value!)
  resize()
  cleanup = () => observer.disconnect()
}
onUnmounted(() => {
  disposed = true
  cleanup?.()
})
</script>

<template>
  <div class="device" :class="{ fallback, unavailable: fallback && step === 'usb' }">
    <canvas ref="canvas" class="scene" :class="{ ready }" aria-hidden="true" @webglcontextlost="showFallback" />
    <div ref="lcd" class="lcd" aria-hidden="true">
      <SetupScreen v-if="ready || fallback" :key="face + '-' + action + '-' + replay"
        :face="face" :action="action" :on-device="onDevice" />
    </div>
    <span v-if="pulse && ready" class="pulse" :style="pulse" aria-hidden="true" />
    <button v-if="canReplay && (ready || fallback) && (step === 'launch' || step === 'restart' || step === 'confirm' || (step === 'usb' && ready && animated))" type="button" class="replay"
      :aria-label="replayLabel" :title="replayLabel" @click="(localAir || pulse) && repeat()" />
  </div>
</template>

<style scoped>
.device { position: relative; overflow: clip; aspect-ratio: 1450 / 1250; }
.scene { position: absolute; inset: 0; width: 100%; height: 100%; opacity: 0; }
.ready { opacity: 1; mask-image: linear-gradient(to right, transparent, black 8%); }
.lcd {
  position: absolute;
  top: 0;
  left: 0;
  width: 720px;
  height: 720px;
  transform-origin: 0 0;
  pointer-events: none;
  visibility: hidden;
}
.fallback .lcd { top: 11.72%; left: 17%; }
.unavailable { display: none; }
.replay { position: absolute; inset: 0; width: 100%; cursor: pointer; }
@media (prefers-reduced-motion: no-preference) {
  .pulse {
    position: absolute;
    width: 12%;
    aspect-ratio: 1;
    border: 2px solid white;
    border-radius: 50%;
    pointer-events: none;
    animation: contact .68s ease-out both;
  }
  @keyframes contact {
    from { transform: translate(-50%, -50%) scale(.48); opacity: 1; }
    to { transform: translate(-50%, -50%) scale(1.75); opacity: 0; }
  }
}
</style>
