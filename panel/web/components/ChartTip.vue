<script setup lang="ts">
import { computed } from 'vue';

import { slotValue } from '../history';
import { useStation } from '../station';
import type { Slot } from '../types';
const props = defineProps<{ slot: Slot; unit: string; fraction: number }>();
const { words } = useStation();
const value = computed(() => slotValue(props.slot));
</script>
<template>
  <span
    class="tip"
    :style="{ left: fraction * 100 + '%', transform: 'translateX(-' + fraction * 100 + '%)' }"
  >
    <span>{{ slot[1] }}</span>
    <b>{{ value === null ? words.NoData : value + ' ' + unit }}</b>
  </span>
</template>
<style scoped>
.tip {
  position: absolute;
  bottom: calc(100% + 6px);
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  justify-content: center;
  gap: 1px 9px;
  width: max-content;
  max-width: 100%;
  border: 1px solid #ffffff24;
  background: #292d2f;
  color: var(--soft);
  padding: 7px 10px;
  box-shadow: 0 3px 12px #0003;
  border-radius: 10px;
  font-size: 12px;
  line-height: 1.35;
  pointer-events: none;
  z-index: 3;
}
.tip b {
  color: var(--ink);
  font-weight: 500;
  overflow-wrap: anywhere;
}
</style>
