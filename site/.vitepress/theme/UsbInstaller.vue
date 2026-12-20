<script setup lang="ts">
import { computed, onMounted, onBeforeUnmount, shallowRef, watch } from 'vue'
import { load, loadUpdateScripts } from './usb-package'
import { connectAdb } from './adb'
import { choose, deviceId, saveStartup, withDevice, type Device, type USB } from './usb-device'
import { readPlan, inspect, install, keep, restart, restoreTrial, requireCheck, type Inspection, type Stage } from './usb-install'
import { errorMessage, useUsbCopy, type UsbError } from './usb-copy'

type InstallerState = 'start' | 'ready' | 'armed' | 'trial' | 'kept' | 'restored' | 'update' | 'updating'
const props = defineProps<{ demoStep?: InstallerState }>()
// Fixed for the lifetime of this instance. Switching modes remounts it.
const demo = import.meta.env.DEV && !!props.demoStep
const emit = defineEmits<{ confirmation: [local: boolean], busy: [active: boolean], restartWizard: [], step: [value: InstallerState] }>()
const copy = useUsbCopy()
const usb = shallowRef<USB>()
const selection = shallowRef<{ id: string, info: Inspection }>()
const onDevice = computed(() => demo || !!selection.value?.info.onDevice)
const handoff = computed(() => onDevice.value && ['armed', 'trial'].includes(state.value))
const state = shallowRef<InstallerState>(demo ? props.demoStep! : 'start')
const selected = computed(() => demo ? state.value !== 'start' : !!selection.value)
const stage = shallowRef<Stage | 'select'>()
const error = shallowRef<{ code: UsbError; reconnect: boolean }>()
const percent = shallowRef(0)
// Display only. Installs read the plan again and check its signature.
const version = shallowRef('')
const ota = shallowRef<boolean>()
const restarting = shallowRef<'manual' | 'requested' | 'unknown'>()
const returning = shallowRef(false)
let proceed: ((write: boolean) => void) | undefined
const actionable = computed(() => state.value === 'update' || state.value === 'ready' || (!onDevice.value && state.value === 'trial'))
const hint = computed(() => state.value === 'ready' && !onDevice.value ? copy.value.legacy : copy.value.hints[state.value])
const step = computed(() => stage.value && ['upload', 'publish', 'commit', 'arm', 'download'].includes(stage.value)
  ? 2 : ({ start: 0, update: 1, updating: 3, ready: 1, armed: 3, trial: 4, kept: 5, restored: 5 })[state.value])

watch(onDevice, value => emit('confirmation', value))
watch(state, value => emit('step', value))
watch(() => !!stage.value, busy => emit('busy', busy))

let disposed = false
let active: Device | undefined
function guard(e: BeforeUnloadEvent) {
  if (stage.value) { e.preventDefault(); e.returnValue = true }
}
onMounted(() => {
  if (demo) {
    if (state.value === 'armed') restarting.value = 'requested'
    return
  }
  if (window.isSecureContext) usb.value = (navigator as Navigator & {usb?: USB}).usb
  window.addEventListener('beforeunload', guard)
  void readPlan(load)
    .then(plan => { if (typeof plan?.version === 'string') version.value = plan.version })
    .catch(() => {})
})
onBeforeUnmount(() => {
  disposed = true
  proceed?.(false)
  window.removeEventListener('beforeunload', guard)
  void active?.close().catch(() => {})
})
function reset() {
  proceed?.(false)
  selection.value = undefined
  returning.value = false
  restarting.value = undefined
  ota.value = undefined
  error.value = undefined
  state.value = 'start'
}
function save() {
  const selected = selection.value
  if (!selected) return
  saveStartup(selected.id, selected.info.original)
}
function progress(next: Stage, count = 0) {
  requireCheck(!disposed)
  stage.value = next
  percent.value = count
}
async function run() {
  if (stage.value || handoff.value || state.value === 'kept' || state.value === 'restored' || state.value === 'updating') return
  if (import.meta.env.DEV && demo) {
    const { preview } = await import('./promo/setup-demo')
    if (disposed || stage.value) return
    for (const [phase, duration, amount] of preview(state.value)) {
      progress(phase, amount)
      await new Promise(resolve => setTimeout(resolve, duration))
      if (disposed) return
    }
    state.value = state.value === 'start' ? 'ready' : 'armed'
    if (state.value === 'armed') restarting.value = 'requested'
    stage.value = undefined
    return
  }
  if (!usb.value) return
  if (proceed) {
    stage.value = 'checking'
    proceed(true)
    return
  }
  if (actionable.value) return
  const previous = selection.value
  stage.value = 'select'
  error.value = undefined
  let writing = false
  try {
    const device = await choose(usb.value)
    progress('checking')
    const id = await deviceId(device)
    requireCheck(!previous || id === previous.id, 'CHANGED')
    const plan = await readPlan(load)
    version.value = plan.version ?? ''
    let scripts: ReturnType<typeof loadUpdateScripts> | undefined
    const updateScripts = () => scripts ??= loadUpdateScripts()
    requireCheck(!disposed)
    active = device
    await withDevice(device, async (input, output) => {
      const adb = await connectAdb(device, input, output)
      const info = await inspect(adb, plan, updateScripts)
      requireCheck(!disposed)
      if (previous) requireCheck(previous.info.hash === info.hash &&
        (info.state === 'trial' || info.state === 'kept'), 'CHANGED')
      selection.value = { id, info }
      restarting.value = undefined
      state.value = info.state === 'fresh' || info.state === 'reuse' ? 'ready' : info.state
      if (!actionable.value) return

      // Keep the same interface until the user accepts or cancels.
      stage.value = undefined
      const accepted = await new Promise<boolean>(resolve => { proceed = resolve })
      proceed = undefined
      if (!accepted || disposed) return
      const current = await inspect(adb, plan, updateScripts)
      requireCheck(!disposed && current.hash === info.hash && current.state === info.state &&
        current.update?.old === info.update?.old && current.work === info.work && current.co2Type === info.co2Type, 'CHANGED')
      writing = true
      if (current.state !== 'trial') {
        restarting.value = await install(adb, plan, current, load, progress)
        state.value = current.update ? 'updating' : 'armed'
        return
      }
      // Compatibility only for previously signed packages without the LCD flow.
      requireCheck(!current.onDevice)
      if (returning.value) {
        await restoreTrial(adb, current, progress)
        state.value = 'restored'
        returning.value = false
      } else {
        ota.value = await keep(adb, plan, current, progress)
        state.value = 'kept'
        if (ota.value) restarting.value = await restart(adb, current, progress)
      }
    })
  } catch (e) {
    if (disposed) return
    if (!['armed', 'updating'].includes(state.value)) reset()
    error.value = { code: errorMessage(e), reconnect: writing }
  } finally {
    active = undefined
    stage.value = undefined
  }
}
</script>

<template>
  <section class="usb-install" :aria-label="copy.title">
    <slot name="heading" :state="state" :stage="stage" :version="version" :installed="selection?.info.update?.version" :returning="returning" :on-device="onDevice">
      <header><span>CGS1 / USB</span><span v-if="version"><template v-if="selection?.info.update">{{ selection.info.update.version }} → </template>{{ version }}</span></header>
      <ol aria-hidden="true">
        <li v-for="(label, i) of copy.steps" :key="label" :class="{ current: i === step, done: i < step }">{{ label }}</li>
      </ol>
    </slot>
    <div role="status" aria-live="polite">
      <template v-if="state === 'armed' && !stage">
        <p v-if="!restarting || restarting === 'manual'">{{ copy.hints.armed }}</p>
        <p v-else-if="restarting === 'unknown'">{{ copy.restartHint.unknown }}</p>
      </template>
      <slot v-if="stage" name="progress" :label="copy.labels[stage]" :percent="stage === 'upload' ? percent : undefined">
        <p>{{ copy.labels[stage] }}<span v-if="stage === 'upload'"> · {{ percent }}%</span>…</p>
        <progress max="100" :value="stage === 'upload' ? percent : undefined" :aria-label="copy.labels[stage]" />
      </slot>
      <p v-else-if="!usb && !demo">{{ copy.unavailable }}</p>
      <p v-else-if="state === 'updating' && restarting === 'unknown'">{{ copy.restartHint.unknown }}</p>
      <p v-else-if="handoff">{{ state === 'armed' ? copy.waitForLaunch : copy.onDevice }}</p>
      <p v-else-if="returning">{{ copy.restoreAsk }}</p>
      <p v-else-if="state === 'armed'">{{ copy.afterRestart }}</p>
      <slot v-else name="hint" :state="state" :hint="hint" :on-device="onDevice" :error="error">
        <p>{{ hint }}</p>
      </slot>
      <p v-if="!stage && state === 'ready' && selection?.info.co2Type === 1">{{ copy.scd30 }}</p>
      <p v-if="!stage && state === 'kept' && restarting && restarting !== 'manual'">{{ copy.restartHint[restarting] }}</p>
      <p v-if="!stage && state === 'kept' && ota !== undefined">{{ ota ? copy.ota.on : copy.ota.off }}</p>
      <p v-if="error" class="failure">{{ copy.errors[error.code] }} <template v-if="error.reconnect">{{ copy.reconnect }}</template></p>
    </div>
    <template v-if="!stage && selected && actionable && state !== 'update' && !returning">
      <button class="save" type="button" :disabled="demo" @click="save">↓ {{ copy.save }}</button>
    </template>
    <div v-if="!stage && returning" class="buttons">
      <button class="primary" type="button" @click="run">{{ copy.restoreConfirm }}</button>
      <button type="button" @click="returning = false">{{ copy.cancel }}</button>
    </div>
    <div v-else-if="!stage && (usb || demo)" class="buttons">
      <button v-if="handoff && state === 'armed'" class="primary" type="button" @click="state = 'trial'">{{ copy.next }} →</button>
      <button v-else-if="state === 'update'" class="primary" type="button" @click="run">{{ copy.labels.update }} {{ version }} →</button>
      <button v-else-if="!handoff && state !== 'kept' && state !== 'restored' && state !== 'updating'" class="primary" type="button" @click="run">{{ copy.labels[state] }} →</button>
      <strong v-else-if="!handoff && state !== 'updating'">✓ {{ copy.labels[state] }}</strong>
      <button v-if="state === 'trial' && !onDevice && selection?.info.profile.restore" type="button" @click="returning = true">{{ copy.restore }}</button>
      <button v-if="selected && !handoff && state !== 'updating'" type="button" @click="reset(); emit('restartWizard')">{{ copy.reset }}</button>
      <slot name="actions" :state="state" :handoff="handoff" />
    </div>
    <slot v-else-if="!stage && !usb && !demo" name="unsupported" />
  </section>
</template>

<style scoped>
.usb-install { margin: 20px 0; padding: clamp(14px, 3vw, 26px); border: 1px solid var(--vp-c-divider); }
header, .buttons { display: flex; align-items: center; gap: 12px; }
header { justify-content: space-between; font: 12px var(--vp-font-family-mono); letter-spacing: .05em; }
.usb-install ol { margin: 24px 0 16px; padding: 0; display: flex; gap: 4px; list-style: none; }
.usb-install li { flex: 1; margin: 0; padding: 6px 0 0; color: var(--vp-c-text-2); border-top: 2px solid var(--vp-c-divider); font: clamp(10px, 2.7vw, 13px) var(--vp-font-family-mono); }
.usb-install li.current, .usb-install li.done { border-color: currentColor; color: var(--vp-c-text-1); }
.usb-install li.current { font-weight: 700; }
.usb-install p { margin: 12px 0; line-height: 1.55; }
progress { width: 100%; accent-color: var(--vp-c-text-1); }
.buttons { flex-wrap: wrap; margin-top: 16px; }
.primary { padding: 10px 18px; border-radius: 3px; background: var(--vp-button-brand-bg); color: var(--vp-button-brand-text); font-weight: 550; }
.save:disabled { opacity: .55; cursor: default; }
.save { text-decoration: underline; text-underline-offset: 4px; }
.failure { border-left: 2px solid var(--vp-c-danger-1); padding-left: 12px; }
</style>
