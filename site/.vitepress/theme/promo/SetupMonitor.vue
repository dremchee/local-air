<script setup lang="ts">
import { withBase } from 'vitepress'
import { onMounted, onUnmounted, shallowRef, watch } from 'vue'
import drawing from '../../../../assets/plates/cgs1-setup.png'
import { drawSetup } from './setup-display'

const props = defineProps<{ step: 'model' | 'debug' | 'usb', action: number }>()
const canvas = shallowRef<HTMLCanvasElement>()
const lcd = shallowRef<HTMLCanvasElement>()
const port = shallowRef<HTMLElement>()
const ready = shallowRef(false)
const rear = shallowRef(false)
const destination = () => ({ model: 0, debug: 1, usb: 2 })[props.step]
let disposed = false
let cleanup: (() => void) | undefined

onMounted(async () => {
  const view = canvas.value!
  const screen = lcd.value!
  const reduce = matchMedia('(prefers-reduced-motion: reduce)')
  let scene
  try {
    const { createAssembly } = await import('./assembly')
    if (disposed) return
    scene = await createAssembly(view, withBase('/promo/assembly.glb'))
  } catch {
    return
  }
  if (disposed) return scene.dispose()
  const model = scene
  const socket = model.anchor('Port_recess')
  let position = destination()
  let frame = 0
  let from = position
  let started = 0
  let duration = 0
  let touch = 1

  function paint(changed = false) {
    model.renderSetup(position, screen, changed)
    if (socket && position === 2) {
      const point = socket.project()
      port.value!.style.left = (point.x + 1) * 50 + '%'
      port.value!.style.top = (1 - point.y) * 50 + '%'
    }
    rear.value = position === 2 && !!socket
  }
  function tick(time: number) {
    const elapsed = Math.max(0, time - started)
    const t = reduce.matches || !duration ? 1 : Math.min(1, elapsed / duration)
    // Keep the current pose when the user reverses direction mid-turn.
    position = t === 1 ? destination() : from + (destination() - from) * t * t * (3 - 2 * t)
    const progress = reduce.matches ? 1 : Math.min(1, Math.max(0, (elapsed - duration * .7) / 550))
    const changed = props.step === 'debug' && progress !== touch
    if (changed) {
      touch = progress
      drawSetup(screen, props.action, touch)
    }
    paint(changed)
    if (t < 1 || (props.step === 'debug' && progress < 1)) frame = requestAnimationFrame(tick)
  }
  const stop = watch(() => [props.step, props.action], () => {
    cancelAnimationFrame(frame)
    from = position
    started = performance.now()
    duration = from === destination() ? 0 : Math.max(from, destination()) > 1 ? 920 : 580
    touch = -1
    tick(started)
  })
  function resize() {
    model.resize()
    paint()
  }
  const observer = new ResizeObserver(resize)
  observer.observe(view)
  resize()
  ready.value = true
  cleanup = () => {
    stop()
    observer.disconnect()
    cancelAnimationFrame(frame)
    model.dispose()
  }
})

watch([lcd, () => props.action, () => props.step], () => {
  if (!ready.value && lcd.value) drawSetup(lcd.value, props.action, 1)
})
onUnmounted(() => {
  disposed = true
  cleanup?.()
})
</script>

<template>
  <div class="device" aria-hidden="true">
    <img v-if="!ready && step === 'model'" :src="drawing" alt="">
    <canvas ref="canvas" class="scene" :class="{ ready }" @webglcontextlost="ready = false" />
    <div v-show="!ready && step === 'debug'" class="front">
      <canvas ref="lcd" width="720" height="720" />
    </div>
    <div ref="port" class="socket" :class="{ visible: rear && ready }" />
  </div>
</template>

<style scoped>
.device { position: relative; aspect-ratio: 1450 / 1250; }
.scene, img { position: absolute; inset: 0; width: 100%; height: 100%; }
.scene { opacity: 0; }
.ready { opacity: 1; }
.front { position: absolute; inset: 4% 17%; border: 1px solid #bbb; border-radius: 7%; display: grid; place-items: center; }
.front canvas { width: 86%; }
.socket {
  position: absolute;
  width: 14%;
  aspect-ratio: 1;
  border-radius: 50%;
  border: 2px solid white;
  opacity: 0;
  transform: translate(-50%, -50%);
}
.visible { opacity: 1; }
@media (prefers-reduced-motion: no-preference) {
  .visible { animation: locate .55s ease-out; }
  @keyframes locate {
    from { opacity: 0; transform: translate(-50%, -50%) scale(1.65); }
  }
}
</style>
