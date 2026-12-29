<script setup lang="ts">
import { computed } from 'vue';

import { statistics } from '../history';
import { useStation } from '../station';
import type { Slot } from '../types';
const props = defineProps<{ slots: Slot[]; unit: string; compact?: boolean }>();
const { words } = useStation();
const stats = computed(() => statistics(props.slots));
</script>
<template>
  <span v-if="stats" class="stats" :class="{ compact }">
    <span>
      {{ words.WebMin }}
      <b>{{ stats.min }}</b>
    </span>
    <span v-if="stats.average !== null">
      {{ words.WebAverage }}
      <b>{{ stats.average }}</b>
    </span>
    <span>
      {{ words.WebMax }}
      <b>{{ stats.max }}</b>
    </span>
    <span v-if="!compact">{{ unit }}</span>
  </span>
</template>
<style scoped>
.stats {
  display: flex;
  align-items: center;
  justify-content: center;
  flex-wrap: wrap;
  gap: 6px 20px;
  font-size: 14px;
  color: var(--soft);
  margin-top: 20px;
  font-variant-numeric: tabular-nums;
}
.stats span {
  white-space: nowrap;
}
.stats b {
  margin-left: 3px;
  color: var(--ink);
  font-weight: 450;
}
.compact {
  justify-content: start;
  gap: 4px 16px;
  font-size: 13px;
  margin: 0;
}
@media (max-width: 550px) {
  .stats {
    gap: 4px 10px;
    font-size: 12px;
  }
  .stats b {
    margin-left: 0;
  }
}
</style>
