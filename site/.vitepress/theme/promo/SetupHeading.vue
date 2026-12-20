<script setup lang="ts">
import { onMounted, shallowRef, watch } from 'vue'
import { useCopy } from '../locales'
import en from '../locales/en/setup'
import ru from '../locales/ru/setup'

const props = defineProps<{
  step: keyof typeof en.steps
  page: number
  previous?: number
  version?: string
  focusOnMount: boolean
}>()
const copy = useCopy(en, ru)
const heading = shallowRef<HTMLElement>()
onMounted(() => {
  if (props.focusOnMount) heading.value?.focus()
})
watch(() => props.step, () => heading.value?.focus(), { flush: 'post' })
</script>

<template>
  <div class="step-title">
    <span class="index" aria-hidden="true">0<span :key="page" class="digit" :data-from="previous">{{ page }}</span></span>
    <h2 ref="heading" tabindex="-1" aria-live="polite">
      <span :key="step">{{ copy.steps[step] }}</span>
      <small v-if="version && ['ready', 'update', 'kept'].includes(step)">Local Air {{ version }}</small>
    </h2>
  </div>
</template>

<style scoped>
.step-title { display: grid; gap: .85em; margin-bottom: 1.6em; }
.step-title .index { overflow: clip; font: 400 clamp(66px, 7.6cqw, 156px)/.86 Archivo, sans-serif; color: #d6d6d6; }
.step-title h2 {
  font-size: clamp(24px, 2.45cqw, 52px);
  font-weight: 430;
  line-height: 1.08;
  letter-spacing: -.025em;
  text-wrap: balance;
  outline: none;
}
small { display: block; font-size: .55em; color: #aaa; letter-spacing: 0; margin-top: .55em; }
@media (prefers-reduced-motion: no-preference) {
  .digit[data-from] {
    display: inline-block;
    position: relative;
    animation: roll .32s cubic-bezier(.3, .05, .15, 1) backwards;
  }
  .digit[data-from]::before {
    content: attr(data-from);
    position: absolute;
    left: 0;
    top: calc(-100% * var(--direction));
  }
  h2 span, small {
    display: block;
    animation: title-in .26s var(--ease-step) backwards;
  }
  @keyframes roll {
    from { transform: translateY(calc(100% * var(--direction))); }
    to { transform: translateY(0); }
  }
  @keyframes title-in {
    from { opacity: 0; transform: translateY(calc(.45em * var(--direction))); }
  }
}
@media (max-width: 760px) {
  .step-title { gap: .65em; margin-bottom: 1.25em; }
  .step-title .index { font-size: 3.5em; }
}
</style>
