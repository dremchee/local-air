<script setup lang="ts">
import { onMounted, shallowRef, watch } from 'vue'
import { useCopy } from '../locales'
import en from '../locales/en/setup'
import ru from '../locales/ru/setup'

const props = defineProps<{ step: keyof typeof en.steps, version?: string, focusOnMount: boolean }>()
const copy = useCopy(en, ru)
const number = { model: 1, debug: 2, start: 3, ready: 4, armed: 5, trial: 6, kept: 6, restored: 6 }
const heading = shallowRef<HTMLElement>()
onMounted(() => {
  if (props.focusOnMount) heading.value?.focus()
})
watch(() => props.step, () => heading.value?.focus(), { flush: 'post' })
</script>

<template>
  <div class="step-title">
    <span class="index" aria-hidden="true">0{{ number[step] }}</span>
    <h2 ref="heading" tabindex="-1" aria-live="polite">
      {{ copy.steps[step] }}
      <small v-if="version && step === 'ready'">Local Air {{ version }}</small>
    </h2>
  </div>
</template>

<style scoped>
.step-title { display: flex; gap: 1.65em; align-items: center; margin-bottom: 1.6em; }
.step-title .index { font: 400 clamp(66px, 7.6cqw, 156px)/.86 Archivo, sans-serif; color: #d6d6d6; }
.step-title h2 {
  font-size: clamp(24px, 2.45cqw, 52px);
  font-weight: 430;
  line-height: 1.08;
  letter-spacing: -.025em;
  text-wrap: balance;
  outline: none;
}
small { display: block; font-size: .55em; color: #aaa; letter-spacing: 0; margin-top: .55em; }
@media (max-width: 760px) {
  .step-title { gap: 1.1em; margin-bottom: 1.25em; }
  .step-title .index { font-size: 3.5em; }
}
</style>
