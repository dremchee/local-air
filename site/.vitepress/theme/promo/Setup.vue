<script setup lang="ts">
import { computed, onMounted, shallowRef } from 'vue'
import UsbInstaller from '../UsbInstaller.vue'
import { useCopy } from '../locales'
import en from '../locales/en/setup'
import ruCopy from '../locales/ru/setup'
import { usePromo } from './usePromo'
import Arrow from './Arrow.vue'
import SetupMonitor from './SetupMonitor.vue'
import SetupHeading from './SetupHeading.vue'
import './promo.css'

const { text, href, alternate, ru } = usePromo()
const copy = useCopy(en, ruCopy)
const busy = shallowRef(false)
const step = shallowRef<'model' | 'debug' | 'usb'>('model')
const action = shallowRef(0)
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
onMounted(() => { mounted.value = true })
</script>

<template>
  <main class="air setup">
    <header class="mast">
      <h1><b>CGS1</b> <span>Local Air<br>{{ copy.title }}</span></h1>
      <nav class="row" :inert="busy" :aria-label="text.nav.guides">
        <a :href="href('install')" target="_blank" rel="noopener">{{ copy.manual }} <Arrow /></a>
        <a :href="alternate(!ru)" :lang="ru ? 'en' : 'ru'">{{ text.nav.otherLabel }}</a>
      </nav>
    </header>
    <div class="workspace">
      <SetupMonitor class="monitor" :step="step" :action="action" />
      <section v-if="step !== 'usb'" class="prepare">
        <SetupHeading :step="step" :focus-on-mount="mounted" />
        <dl v-if="step === 'model'">
          <div><dt>{{ copy.model }}</dt><dd>{{ copy.device }}</dd></div>
          <div><dt>{{ copy.firmware }}</dt><dd>4.1.8_0287</dd></div>
        </dl>
        <div v-else class="instructions">
          <button v-for="(label, i) of instructions" :key="label"
            type="button" :aria-current="i === action ? 'step' : undefined" @click="action = i">
            {{ label }}
          </button>
          <span class="sr-only" aria-live="polite">{{ instructions[action] }}</span>
        </div>
        <div class="controls">
          <button type="button" class="primary" @click="next">{{ copy.next }} →</button>
          <button v-if="step === 'debug'" type="button" @click="back">{{ copy.back }}</button>
        </div>
      </section>
      <UsbInstaller v-else class="wizard" @busy="busy = $event" @restart-wizard="step = 'model'">
        <template #heading="{ state, stage, version, returning }">
          <SetupHeading :step="returning ? 'restored' : state" :version="version" focus-on-mount />
          <p v-if="stage && state !== 'start'" class="note">{{ copy.busy }}</p>
        </template>
        <template #hint="{ state, hint, error }">
          <template v-if="state === 'start'">
            <p v-if="!error">{{ copy.connect }} {{ copy.select }}</p>
          </template>
          <template v-else-if="state === 'ready'">
            <p>{{ copy.ready }}</p>
            <p class="note">{{ copy.preview }}</p>
          </template>
          <p v-else-if="state === 'trial'">{{ copy.trial }}</p>
          <p v-else>{{ hint }}</p>
        </template>
        <template #actions="{ state }">
          <button v-if="state === 'start'" type="button" @click="step = 'debug'">{{ copy.back }}</button>
          <a v-if="state === 'kept'" :href="href('guide')">{{ copy.guide }} <Arrow /></a>
        </template>
        <template #unsupported>
          <button type="button" @click="step = 'debug'">{{ copy.back }}</button>
        </template>
      </UsbInstaller>
    </div>
    <footer class="row" :inert="busy">
      <a :href="href()">← {{ copy.home }}</a>
      <span v-if="step !== 'usb'">{{ copy.browser }}</span>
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
.mast nav {
  font: 400 clamp(15px, 1.26cqw, 22px)/1.4 var(--vp-font-family-base);
  text-transform: none;
  letter-spacing: 0;
  padding: .8cqw .75cqw 0 0;
}
.workspace {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 6cqw;
  align-items: center;
  margin: 3cqw 6cqw 4cqw 4cqw;
}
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
  .instructions button { transition: color .2s; }
  .instructions button::before { transition: background-color .2s; }
}
dt, .note, footer span { color: #aaa; }
dd { font-weight: 450; text-align: right; }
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
.setup :deep(.primary:enabled:hover) { background: white; }
.setup :deep(button:not(.primary):hover) { text-decoration: underline; text-underline-offset: .25em; }
.wizard :deep(label), .note, .wizard :deep(.save) { font-size: max(.88em, 15px); }
.wizard .note { margin-block: .75em; line-height: 1.4; }
.wizard :deep(.failure) { border: 0; padding: 0; }
footer.row {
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
  .mast h1 { gap: .16em; }
  .mast nav a { white-space: nowrap; }
  .mast h1 span { font-size: clamp(10px, 2.6cqw, 14px); }
  footer.row { margin: 0 5cqw; gap: .8em; }
  dl div { gap: .8em; }
}
</style>
