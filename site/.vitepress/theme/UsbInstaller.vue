<script setup lang="ts">
import { computed, onMounted, onBeforeUnmount, shallowRef } from 'vue'
import { withBase } from 'vitepress'
import { connectAdb } from './adb'
import { choose, deviceId, saveStartup, withDevice, type Device, type USB } from './usb-device'
import { readPlan, inspect, install, keep, requireCheck, type Inspection, type Stage } from './usb-install'
import { errorMessage, useUsbCopy, type UsbError } from './usb-copy'

const copy = useUsbCopy()
const usb = shallowRef<USB>()
const selection = shallowRef<{ device: Device; id: string; info: Inspection }>()
const state = shallowRef<'start' | 'ready' | 'armed' | 'trial' | 'kept'>('start')
const stage = shallowRef<Stage | 'select'>()
const error = shallowRef<{ code: UsbError; reconnect: boolean }>()
const percent = shallowRef(0)
// Display only. Installs read the plan again and check its signature.
const version = shallowRef('')
const ota = shallowRef<boolean>()
const confirmed = shallowRef(false)
const downloaded = shallowRef(false)
const actionable = computed(() => state.value === 'ready' || state.value === 'trial')
const step = computed(() => stage.value && ['upload', 'publish', 'arm', 'download'].includes(stage.value)
  ? 2 : ({ start: 0, ready: 1, armed: 3, trial: 4, kept: 5 })[state.value])

let disposed = false
let active: Device | undefined
function guard(e: BeforeUnloadEvent) {
  if (stage.value) { e.preventDefault(); e.returnValue = true }
}
onMounted(() => {
  if (window.isSecureContext) usb.value = (navigator as Navigator & {usb?: USB}).usb
  window.addEventListener('beforeunload', guard)
  void fetch(withBase('/usb/plan.json'), { credentials: 'omit' })
    .then(r => r.ok ? r.json() : undefined)
    .then(plan => { if (typeof plan?.version === 'string') version.value = plan.version })
    .catch(() => {})
})
onBeforeUnmount(() => {
  disposed = true
  window.removeEventListener('beforeunload', guard)
  void active?.close().catch(() => {})
})
function reset() {
  selection.value = undefined
  confirmed.value = downloaded.value = false
  error.value = undefined
  state.value = 'start'
}
function save() {
  const selected = selection.value
  if (!selected) return
  saveStartup(selected.id, selected.info.original)
  downloaded.value = true
}
function progress(next: Stage, count = 0) {
  requireCheck(!disposed)
  stage.value = next
  percent.value = count
}
async function load(file: string) {
  try {
    const response = await fetch(withBase('/usb/' + file), {
      mode: 'same-origin', credentials: 'omit', redirect: 'error', signal: AbortSignal.timeout(60000),
    })
    requireCheck(response.ok)
    return new Uint8Array(await response.arrayBuffer())
  } catch {
    throw new Error('PACKAGE')
  }
}
async function run() {
  if (stage.value || !usb.value || state.value === 'kept') return
  const previous = selection.value
  const commit = actionable.value
  if (commit && (!previous || !confirmed.value || !downloaded.value)) return
  stage.value = 'select'
  error.value = undefined
  try {
    const device = commit && previous ? previous.device : await choose(usb.value)
    progress('checking')
    const id = await deviceId(device)
    requireCheck(!previous || id === previous.id, 'CHANGED')
    const plan = await readPlan(load)
    requireCheck(!disposed)
    active = device
    await withDevice(device, async (input, output) => {
      const adb = await connectAdb(device, input, output)
      const info = await inspect(adb, plan)
      if (previous) requireCheck(previous.info.hash === info.hash, 'CHANGED')
      if (commit && previous) {
        requireCheck(previous.info.state === info.state && previous.info.work === info.work, 'CHANGED')
        if (info.state === 'trial') {
          ota.value = await keep(adb, plan, info, progress)
          state.value = 'kept'
        } else {
          await install(adb, plan, info, load, progress)
          state.value = 'armed'
        }
      } else {
        state.value = info.state === 'fresh' || info.state === 'reuse' ? 'ready' : info.state
      }
      selection.value = { device, id, info }
      confirmed.value = false
    })
  } catch (e) {
    reset()
    error.value = { code: errorMessage(e), reconnect: commit }
  } finally {
    active = undefined
    stage.value = undefined
  }
}
</script>

<template>
  <section class="usb-install" :aria-label="copy.title">
    <header><span>CGS1 / USB</span><span v-if="version">{{ version }}</span></header>
    <ol aria-hidden="true">
      <li v-for="(label, i) of copy.steps" :key="label" :class="{ current: i === step, done: i < step }">{{ label }}</li>
    </ol>
    <div role="status" aria-live="polite">
      <p v-if="stage">{{ copy.labels[stage] }}<span v-if="stage === 'upload'"> · {{ percent }}%</span>…</p>
      <p v-else-if="!usb">{{ copy.unavailable }}</p>
      <p v-else>{{ copy.hints[state] }}</p>
      <p v-if="!stage && state === 'kept' && ota !== undefined">{{ ota ? copy.ota.on : copy.ota.off }}</p>
      <p v-if="error" class="failure">{{ copy.errors[error.code] }} <template v-if="error.reconnect">{{ copy.reconnect }}</template></p>
    </div>
    <progress v-if="stage" max="100" :value="stage === 'upload' ? percent : undefined" />
    <template v-if="!stage && selection && actionable">
      <button class="save" type="button" @click="save">↓ {{ copy.save }}</button>
      <label v-if="downloaded">
        <input v-model="confirmed" type="checkbox">
        {{ state === 'trial' ? copy.confirmKeep : copy.confirmInstall }}
      </label>
    </template>
    <div v-if="!stage && usb" class="buttons">
      <button v-if="state !== 'kept'" class="primary" type="button" :disabled="actionable && !confirmed" @click="run">{{ copy.labels[state] }} →</button>
      <strong v-else>✓ {{ copy.labels.kept }}</strong>
      <button v-if="selection" type="button" @click="reset">{{ copy.reset }}</button>
    </div>
  </section>
</template>

<style scoped>
.usb-install { margin: 20px 0; padding: clamp(14px, 3vw, 26px); border: 1px solid var(--vp-c-divider); }
header, .buttons, label { display: flex; align-items: center; gap: 12px; }
header { justify-content: space-between; font: 12px var(--vp-font-family-mono); letter-spacing: .05em; }
.usb-install ol { margin: 24px 0 16px; padding: 0; display: flex; gap: 4px; list-style: none; }
.usb-install li { flex: 1; margin: 0; padding: 6px 0 0; color: var(--vp-c-text-2); border-top: 2px solid var(--vp-c-divider); font: clamp(10px, 2.7vw, 13px) var(--vp-font-family-mono); }
.usb-install li.current, .usb-install li.done { border-color: currentColor; color: var(--vp-c-text-1); }
.usb-install li.current { font-weight: 700; }
.usb-install p { margin: 12px 0; line-height: 1.55; }
progress { width: 100%; accent-color: var(--vp-c-text-1); }
.buttons { flex-wrap: wrap; margin-top: 16px; }
.primary { padding: 10px 18px; border-radius: 3px; background: var(--vp-button-brand-bg); color: var(--vp-button-brand-text); font-weight: 550; }
.primary:disabled { opacity: .5; cursor: default; }
.save { text-decoration: underline; text-underline-offset: 4px; }
label { margin-top: 12px; font-size: 15px; line-height: 1.4; }
input { flex: none; width: 18px; height: 18px; accent-color: var(--vp-c-text-1); }
.failure { border-left: 2px solid var(--vp-c-danger-1); padding-left: 12px; }
</style>
