<script setup lang="ts">
defineProps<{ label: string, percent?: number }>()
</script>

<template>
  <div class="status">
    <span :key="label" class="phase">{{ label }}</span>
    <span v-if="percent !== undefined" class="value">{{ percent }}%</span>
  </div>
  <div class="track">
    <progress max="100" :value="percent" :aria-label="label" />
    <span v-if="percent === undefined" class="waiting" />
    <span v-else class="fill" :style="{ transform: 'scaleX(' + percent / 100 + ')' }" />
  </div>
</template>

<style scoped>
.status { display: flex; justify-content: space-between; gap: 1em; align-items: baseline; }
.value { font-variant-numeric: tabular-nums; }
.track { position: relative; margin-top: 1em; height: 2px; overflow: hidden; background: var(--vp-c-divider); }
progress { position: absolute; inset: 0; opacity: 0; }
.track span { display: block; height: 100%; background: currentColor; }
.fill { transform-origin: left; }
.waiting { width: 25%; transform: translateX(150%); }
@media (prefers-reduced-motion: no-preference) {
  .phase { animation: phase-in .18s var(--ease-step); }
  @keyframes phase-in {
    from { opacity: 0; transform: translateY(5px); }
  }
  .fill { transition: transform .18s linear; }
  .waiting { animation: slide 1.4s ease-in-out infinite alternate; }
  @keyframes slide {
    from { transform: translateX(0); }
    to { transform: translateX(300%); }
  }
}
</style>
