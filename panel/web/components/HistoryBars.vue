<script setup lang="ts">
import type { Slot } from '../types';
import ChartTip from './ChartTip.vue';

// Keep the series independent of the cursor so scrubbing only updates the guide and labels.
defineProps<{ slots: Slot[]; index: number | null; unit: string }>();
</script>
<template>
  <span class="bars" aria-hidden="true">
    <ChartTip
      v-if="index !== null"
      :slot="slots[index]"
      :unit="unit"
      :fraction="(index + 0.5) / slots.length"
    />
    <span
      class="bar"
      v-for="([, , high, low], i) in slots"
      :key="i"
      :class="{ range: low }"
      :style="
        high
          ? {
              height: Math.max(3, (high[1] - (low?.[1] ?? 0)) * 0.095) + '%',
              bottom: (low?.[1] ?? 0) * 0.095 + '%',
            }
          : undefined
      "
    />
  </span>
</template>
<style scoped>
.bars {
  position: relative;
  cursor: crosshair;
  width: 100%;
  height: 68px;
  display: flex;
  align-items: end;
  touch-action: pan-y;
}
.bars .bar {
  position: relative;
  flex: 1;
  margin-inline: 1px;
  border-radius: 5px 5px 0 0;
  background: var(--tone);
  pointer-events: none;
}
.bars .bar.range {
  border-radius: 20px;
  margin-inline: 0.55%;
  background: linear-gradient(var(--tone), color-mix(in srgb, var(--tone) 55%, transparent));
}
@media (max-width: 850px) {
  .bars .bar {
    margin-inline: 0.5px;
  }
}
</style>
