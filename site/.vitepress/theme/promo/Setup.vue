<script setup lang="ts">
import { computed, nextTick, onMounted, shallowRef, watch } from 'vue'
import { readPlan } from '../usb-install'
import { load } from '../usb-package'
import UsbInstaller from '../UsbInstaller.vue'
import { useData, withBase } from 'vitepress'
import { useCopy, useLanguage } from '../locales'
import en from '../locales/en/setup'
import ruCopy from '../locales/ru/setup'
import Arrow from './Arrow.vue'
import SetupMonitor from './SetupMonitor.vue'
import SetupProgress from './SetupProgress.vue'
import SetupHeading from './SetupHeading.vue'
import './setup.css'

const { theme } = useData<{ releaseVersion?: string }>()
const language = useLanguage()
const copy = useCopy(en, ruCopy, language)
const root = computed(() => language.value === 'ru' ? '/ru/' : '/')
const other = computed(() => language.value === 'ru' ? 'en' : 'ru')
const release = shallowRef(theme.value.releaseVersion ?? '')
const title = computed(() => copy.value.title.replace('{version}', release.value ? ' ' + release.value : ''))
const busy = shallowRef(false)
type InstallerStep = Exclude<keyof typeof en.steps, 'model' | 'debug'>
const localConfirmation = shallowRef(false)
const installerStep = shallowRef<InstallerStep>('start')
const step = shallowRef<'model' | 'debug' | 'usb'>('model')
const monitorStep = computed(() => {
  if (step.value !== 'usb' || installerStep.value === 'start') return step.value
  if (installerStep.value === 'restored') return 'model'
  if (installerStep.value === 'ready') return 'launch'
  if (installerStep.value === 'trial' && (demo.value || localConfirmation.value)) return 'confirm'
  if (installerStep.value === 'armed' || installerStep.value === 'updating') return 'restart'
  return 'home'
})
const action = shallowRef(0)
const monitor = shallowRef<InstanceType<typeof SetupMonitor>>()
const dev = import.meta.env.DEV
const demo = shallowRef(false)
const visit = shallowRef(0)
const pages = ['model', 'debug', 'start', 'ready', 'armed', 'trial'] as const
const current = computed(() => step.value !== 'usb' ? step.value : installerStep.value)
const page = computed(() => {
  if (current.value === 'update') return 4
  if (current.value === 'updating') return 5
  if (current.value === 'kept' || current.value === 'restored') return 6
  return pages.findIndex(name => name === current.value) + 1
})
const previousPage = shallowRef<number>()
const keyboard = shallowRef(false)
const workspace = shallowRef<HTMLElement>()
watch(page, (_, previous) => { previousPage.value = previous })

// Ease the centered panel from its last visible position without remounting USB.
let movement: Animation | undefined
let measuring = false
watch([current, busy], async () => {
  const root = workspace.value
  if (!root || measuring || keyboard.value || matchMedia('(prefers-reduced-motion: reduce)').matches) return
  const column = () => root.querySelector<HTMLElement>('.prepare, .wizard')
  const top = (el: HTMLElement) => el.getBoundingClientRect().top + window.scrollY
  const old = column()
  if (!old) return
  const before = top(old)
  movement?.cancel()
  // A single USB response can update both the step and the busy state.
  measuring = true
  await nextTick()
  measuring = false
  const panel = column()
  if (!panel) return
  const offset = before - top(panel)
  if (Math.abs(offset) < 1) return
  movement = panel.animate([
    { transform: `translateY(${offset}px)` }, { transform: 'translateY(0)' },
  ], { duration: 290, easing: 'cubic-bezier(.22, 1, .36, 1)' })
})

function previewPage(number: number) {
  if (!dev || busy.value) return
  const target = pages[number - 1] ?? 'model'
  demo.value = number !== 0
  visit.value++
  action.value = target === 'start' ? instructions.value.length - 1 : 0
  if (target === 'model' || target === 'debug') {
    step.value = target
    installerStep.value = 'start'
  } else {
    step.value = 'usb'
    installerStep.value = target
  }
}

if (dev) {
  onMounted(() => {
    const query = new URLSearchParams(location.search)
    if (query.has('demo')) previewPage(Math.min(pages.length, Number(query.get('demo')) || 1))
  })
  watch([demo, page], () => {
    const url = new URL(location.href)
    if (demo.value) url.searchParams.set('demo', String(page.value))
    else url.searchParams.delete('demo')
    history.replaceState(history.state, '', url)
  })
}
function selectAction(index: number) {
  if (index === action.value) monitor.value?.repeat()
  else action.value = index
}
const instructions = computed(() => [copy.value.gear, copy.value.about, copy.value.tap, copy.value.enable])
function next() {
  if (step.value === 'model') {
    action.value = 0
    step.value = 'debug'
  } else if (action.value < instructions.value.length - 1) action.value++
  else step.value = 'usb'
}
function back() {
  if (action.value) action.value--
  else step.value = 'model'
}
// Leave focus alone on page load. After that, remounting a step is navigation.
const mounted = shallowRef(false)
onMounted(() => {
  mounted.value = true
  void readPlan(load).then(plan => { release.value = plan.version }).catch(() => { release.value = '' })
})
</script>

<template>
  <main class="air setup" :class="{ keyboard }" @pointerdown="keyboard = false" @keydown="keyboard = true">
    <header class="mast">
      <hgroup>
        <img :src="withBase('/favicon.svg?v=5')" alt="" />
        <h1>{{ demo ? copy.demo : title }}</h1>
        <p v-if="!demo">{{ copy.subtitle }}</p>
      </hgroup>
      <nav class="row" :inert="busy" :aria-label="copy.navigation">
        <a :href="withBase(root + 'docs')" target="_blank" rel="noopener">{{ copy.docs }} <Arrow /></a>
        <a :href="withBase(other === 'ru' ? '/ru/' : '/') + (demo ? '?demo=' + page : '')" :lang="other">{{ other.toUpperCase() }}</a>
      </nav>
    </header>
    <div ref="workspace" class="workspace" :class="{ reverse: previousPage && page < previousPage }">
      <SetupMonitor ref="monitor" class="monitor" :step="monitorStep" :action="action"
        :on-device="installerStep === 'armed' && (demo || localConfirmation)" :can-replay="!busy" />
      <section v-if="step !== 'usb'" class="prepare">
        <SetupHeading :step="step" :page="page" :previous="previousPage" :focus-on-mount="mounted" />
        <dl v-if="step === 'model'">
          <div><dt>{{ copy.model }}</dt><dd>{{ copy.device }}</dd></div>
          <div><dt>{{ copy.firmware }}</dt><dd>4.1.8_0287</dd></div>
        </dl>
        <div v-else class="instructions">
          <button v-for="(label, i) of instructions" :key="label"
            type="button" :aria-current="i === action ? 'step' : undefined" @click="selectAction(i)">
            <span>{{ label }}</span>
          </button>
          <span class="sr-only" aria-live="polite">{{ instructions[action] }}</span>
        </div>
        <div :key="step" class="controls">
          <button type="button" class="primary" @click="next">{{ copy.next }} →</button>
          <button v-if="step === 'debug'" type="button" @click="back">{{ copy.back }}</button>
        </div>
      </section>
      <UsbInstaller v-else :key="visit" class="wizard" :demo-step="demo ? installerStep : undefined"
        @confirmation="localConfirmation = $event" @busy="busy = $event" @step="installerStep = $event" @restart-wizard="step = 'model'; installerStep = 'start'">
        <template #heading="{ state, stage, version, installed, returning }">
          <SetupHeading :step="returning ? 'restored' : state" :page="page" :previous="previousPage"
            :version="installed ? installed + ' → ' + version : version" focus-on-mount />
          <p v-if="stage && state !== 'start'" class="note">{{ copy.busy }}</p>
        </template>
        <template #progress="{ label, percent }">
          <SetupProgress :label="label" :percent="percent" />
        </template>
        <template #hint="{ state, hint, error, onDevice }">
          <template v-if="state === 'start'">
            <p v-if="!error">{{ copy.connect }} {{ copy.select }}</p>
          </template>
          <template v-else-if="state === 'ready'">
            <p>{{ onDevice ? copy.ready : hint }}</p>
            <p class="note">{{ copy.preview }}</p>
          </template>
          <p v-else-if="state === 'trial'">{{ copy.trial }}</p>
          <p v-else>{{ hint }}</p>
        </template>
        <template #actions="{ state, handoff }">
          <button v-if="state === 'start'" type="button" @click="step = 'debug'">{{ copy.back }}</button>
          <a v-if="state === 'kept' || (handoff && state === 'trial')" class="primary" :href="withBase(root + 'guide')">{{ copy.guide }} <Arrow /></a>
        </template>
        <template #unsupported>
          <button type="button" @click="step = 'debug'">{{ copy.back }}</button>
        </template>
      </UsbInstaller>
    </div>
    <footer class="row" :inert="busy">
      <a :href="withBase(root + 'install')" target="_blank" rel="noopener">{{ copy.manual }} <Arrow /></a>
      <nav v-if="dev && demo" class="pages" :aria-label="copy.demo">
        <button v-for="(name, i) of pages" :key="name" type="button" :title="copy.steps[name]"
          :aria-label="'0' + (i + 1) + ' ' + copy.steps[name]" :aria-current="page === i + 1 ? 'step' : undefined"
          @click="previewPage(i + 1)">0{{ i + 1 }}</button>
      </nav>
      <button v-if="dev" type="button" class="demo" @click="previewPage(demo ? 0 : 1)">
        {{ demo ? copy.exitDemo : copy.demo }}
      </button>
      <span v-if="!demo && step !== 'usb'">{{ copy.browser }}</span>
    </footer>
  </main>
</template>

<style scoped>
.setup {
  display: grid;
  grid-template-rows: auto 1fr auto;
  --vp-c-text-1: #dedede;
  --vp-c-divider: #393939;
  --vp-c-brand-1: white;
}
[inert] { opacity: .5; }
.setup .mast {
  gap: 4cqw;
  padding: 2.2cqw 4cqw 0;
  font: inherit;
  letter-spacing: inherit;
  text-transform: none;
}
.mast hgroup { display: grid; grid-template-columns: auto 1fr; column-gap: .8em; }
.mast hgroup img { width: clamp(36px, 4.2cqw, 74px); grid-row: 1 / 3; color-scheme: dark; }
.mast hgroup p { margin-top: .35em; color: var(--vp-c-text-1); }
.setup .mast h1 {
  display: block;
  max-width: 24em;
  font: 430 clamp(27px, 3.6cqw, 70px)/1.08 var(--vp-font-family-base);
  letter-spacing: -.035em;
  text-wrap: balance;
}
.mast nav {
  flex-shrink: 0;
  font: 400 clamp(15px, 1.26cqw, 22px)/1.4 var(--vp-font-family-base);
  text-transform: none;
  letter-spacing: 0;
  padding: .8cqw .75cqw 0 0;
}
.workspace {
  --direction: 1;
  --ease-step: cubic-bezier(.22, 1, .36, 1);
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 6cqw;
  align-items: center;
  margin: 3cqw 6cqw 4cqw 4cqw;
}
.workspace:has(.monitor.unavailable) { grid-template-columns: minmax(0, 34em); justify-content: center; }
.workspace.reverse { --direction: -1; }
.monitor { width: min(100%, 66svh); height: auto; justify-self: center; }
.prepare, .wizard.usb-install { margin: 0; padding: 0; border: 0; min-width: 0; }
dl div, .instructions button {
  display: flex;
  justify-content: space-between;
  align-items: baseline;
  padding-block: .9em;
  border-top: 1px solid #393939;
}
.instructions button {
  width: 100%;
  color: #aaa;
  text-align: left;
  align-items: center;
  justify-content: flex-start;
  padding-block: .72em;
  gap: .8em;
}
.instructions button::before { content: ''; width: .42em; height: .42em; border-radius: 50%; flex: none; border: 1px solid #777; }
.instructions button[aria-current], .instructions button:hover { color: white; }
.instructions button[aria-current]::before { background: currentColor; border-color: currentColor; }
.sr-only { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
@media (prefers-reduced-motion: no-preference) {
  dl div, .instructions button, .controls,
  .wizard :deep([role="status"] > p),
  .wizard :deep(.buttons),
  .wizard :deep(.save) {
    animation: reveal .24s var(--ease-step) .045s backwards;
  }
  dl div:nth-child(2), .instructions button:nth-child(2) { animation-delay: .07s; }
  .instructions button:nth-child(3) { animation-delay: .095s; }
  .instructions button:nth-child(4), .controls { animation-delay: .12s; }
  .setup.keyboard .workspace :deep(:is(.prepare, .wizard) :not(.waiting)) {
    animation-duration: 0s;
    animation-delay: 0s;
  }
  @keyframes reveal {
    from { opacity: 0; transform: translateY(calc(10px * var(--direction))); }
  }
  .instructions button, .pages button { transition: color .18s, border-color .18s; }
  .instructions button::before { transition: background-color .18s, border-color .18s, transform .2s var(--ease-step); }
  .instructions button span { transition: transform .22s var(--ease-step); }
  .setup:not(.keyboard) .instructions button[aria-current]::before { transform: scale(1.25); }
  .setup:not(.keyboard) .instructions button[aria-current] span { transform: translateX(.2em); }
  .setup :deep(.primary) { transition: transform .14s var(--ease-step), background-color .18s; }
  .setup:not(.keyboard) :deep(.primary:enabled:active) { transform: scale(.97); }
}
dt, .note, footer span { color: #aaa; }
dd, .mast hgroup { display: grid; grid-template-columns: auto 1fr; column-gap: .8em; }
.mast hgroup img { width: clamp(36px, 4.2cqw, 74px); grid-row: 1 / 3; color-scheme: dark; }
.mast hgroup p { font-weight: 450; }
dd { text-align: right; }
.controls, .wizard :deep(.buttons) { display: flex; align-items: center; flex-wrap: wrap; margin-top: 1.7em; gap: 1.5em; }
.setup :deep(button) { font: inherit; min-height: 44px; }
.setup :deep(.primary) {
  padding: .72em 1.45em;
  background: #dedede;
  color: #0d0d0d;
  border-radius: 2px;
  font-weight: 520;
  line-height: 1.35;
}
.setup :deep(.primary:enabled:hover), .setup a.primary:is(:hover, :focus-visible) {
  background: white;
  color: #0d0d0d;
  text-decoration: none;
}
.setup :deep(button:not(.primary):hover) { text-decoration: underline; text-underline-offset: .25em; }
.note, .wizard :deep(.save) { font-size: max(.88em, 15px); }
.wizard .note { margin-block: .75em; line-height: 1.4; }
.wizard :deep(.failure) { border: 0; padding: 0; }
.pages { display: flex; font-variant-numeric: tabular-nums; }
.pages button { width: 2.6em; color: #999; border-top: 1px solid #393939; }
.pages button[aria-current] { color: white; border-color: currentColor; }
.demo { color: #aaa; }
footer.row {
  align-items: center;
  margin: 0 4cqw;
  border-top: 1px solid #393939;
  padding-block: 1.5em;
  justify-content: space-between;
  font-size: max(14px, .86em);
}
@media (max-width: 760px) {
  .workspace { grid-template-columns: 1fr; gap: 1em; margin: 1.5em 5cqw 2em; align-content: center; }
  .monitor { width: min(84cqw, 36svh); }
  .mast nav { flex-direction: column-reverse; gap: .4em; align-items: flex-end; font-size: 14px; padding-top: 0; }
  .setup .mast { padding-top: 5cqw; }
  .mast nav a { white-space: nowrap; }
  footer.row { margin: 0 5cqw; gap: .8em; }
  .pages { order: 1; width: 100%; }
  .pages button { flex: 1; }
  dl div { gap: .8em; }
}
@media (max-width: 480px) {
  .setup .mast { flex-direction: column; }
  .mast nav { flex-direction: row; gap: .5em 1.25em; }
}
</style>
