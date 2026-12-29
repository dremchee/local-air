<script setup lang="ts">
import { computed, shallowRef, useId, watch } from 'vue';

import { slotIndex } from '../history';
import type { Series } from '../types';
import ChartTip from './ChartTip.vue';
const props = defineProps<{ data: Series; large: boolean }>();
const id = useId();
const cursor = shallowRef<number | null>(null);
const fraction = computed(() => (cursor.value === null ? 0 : cursor.value / (props.data.slots.length - 1)));
const slot = computed(() => (cursor.value === null ? null : props.data.slots[cursor.value]));
function inspect(e?: PointerEvent) {
  const next = e ? slotIndex(e, props.data.slots.length, false) : null;
  cursor.value = next;
}
watch(
  () => props.data,
  () => inspect(),
);
const scale = computed(() => {
  const points = props.data.slots.flatMap(([, , high, low]) => (high ? [high, low ?? high] : []));
  const top = points.find((p) => p[1] === 1000)?.[0];
  const base = points.find((p) => p[1] === 0)?.[0];
  if (!top || !base || !Number.isFinite(Number(top) + Number(base))) return [];
  const digits = top.split('.')[1]?.length ?? 0;
  const middle = ((Number(top) + Number(base)) / 2).toFixed(digits);
  return [top, middle, base];
});
type Pixel = { x: number; y: number };
// One cubic segment per sample. Keep the handles between adjacent values,
// with a horizontal tangent at each extremum so peaks don't overshoot.
function curve(points: Pixel[]) {
  const slopes = points.map(({ y }, i) => {
    const left = y - points[i - 1]?.y;
    const right = points[i + 1]?.y - y;
    return left * right > 0 ? (2 * left * right) / (left + right) : 0;
  });
  let path = points[0].x + ',' + points[0].y;
  for (let i = 1; i < points.length; i++) {
    const a = points[i - 1],
      b = points[i],
      dx = (b.x - a.x) / 3;
    path += `C${a.x + dx},${a.y + slopes[i - 1] / 3} ${b.x - dx},${b.y - slopes[i] / 3} ${b.x},${b.y}`;
  }
  return path;
}
const monthly = computed(() => props.data.window === '30d');
const graph = computed(() => {
  const slots = props.data.slots;
  const top: Pixel[] = [],
    bottom: Pixel[] = [];
  let line = '',
    lower = '',
    fill = '';
  let last: Pixel | undefined;
  function finish() {
    if (!top.length) return;
    const upper = curve(top);
    if (top.length === 1) {
      // A single day is still a range. Never join it across a missing day.
      line += `M${upper}V${bottom[0].y}`;
    } else {
      line += `M${upper}`;
      if (monthly.value) {
        const back = curve(bottom.reverse());
        lower += `M${back}`;
        fill += `M${upper}L${back}Z`;
      } else {
        fill += `M${upper}V104H${top[0].x}Z`;
      }
    }
    top.length = bottom.length = 0;
  }
  slots.forEach(([, , high, low], i) => {
    if (!high) return finish();
    const x = (i * 600) / (slots.length - 1);
    last = { x, y: 98 - high[1] * 0.092 };
    top.push(last);
    bottom.push({ x, y: 98 - (low ?? high)[1] * 0.092 });
  });
  finish();
  return { line, lower, fill, last };
});
const axis = computed(() =>
  [0, 0.25, 0.5, 0.75, 1].map((n) => props.data.slots[Math.round(n * (props.data.slots.length - 1))][1]),
);
</script>
<template>
  <span class="trend" :class="{ large }" aria-hidden="true">
    <span
      class="plot"
      @pointermove="inspect"
      @pointerdown="inspect"
      @pointercancel="inspect()"
      @pointerleave="inspect()"
    >
      <span v-if="large" class="scale"><span v-for="(mark, i) in scale" :key="i">{{ mark }}</span></span>
      <svg viewBox="0 0 600 104" preserveAspectRatio="none">
        <defs>
          <linearGradient :id="id" x1="0" x2="0" y1="0" y2="1">
            <stop stop-color="currentColor" stop-opacity=".29" />
            <stop offset="1" stop-color="currentColor" :stop-opacity="monthly ? 0.08 : 0" />
          </linearGradient>
        </defs>
        <path :d="graph.fill" :fill="'url(#' + id + ')'" />
        <path
          v-if="monthly"
          :d="graph.lower"
          stroke="currentColor"
          opacity=".58"
          stroke-width="1.3"
          fill="none"
          vector-effect="non-scaling-stroke"
        />
        <path
          :d="graph.line"
          stroke="currentColor"
          :stroke-width="large ? 2 : 1.65"
          fill="none"
          stroke-linecap="round"
          stroke-linejoin="round"
          vector-effect="non-scaling-stroke"
        />
      </svg>
      <template v-if="slot">
        <ChartTip :slot="slot" :unit="data.unit" :fraction="fraction" />
        <span class="cursor" :style="{ left: fraction * 100 + '%' }">
          <i v-if="slot[2]" :style="{ top: (98 - slot[2][1] * 0.092) / 1.04 + '%' }" />
          <i v-if="slot[3]" :style="{ top: (98 - slot[3][1] * 0.092) / 1.04 + '%' }" />
        </span>
      </template>
      <i
        v-else-if="large && !monthly && graph.last"
        :style="{ left: graph.last.x / 6 + '%', top: graph.last.y / 1.04 + '%' }"
      />
    </span>
    <span v-if="large" class="axis"><span v-for="(label, i) in axis" :key="i">{{ label }}</span></span>
  </span>
</template>
<style scoped>
.trend,
.plot,
svg {
  display: block;
  width: 100%;
  min-width: 0;
}
.cursor {
  position: absolute;
  inset-block: 0;
  width: 1px;
  background: #ffffff88;
  pointer-events: none;
}
.cursor i {
  width: 8px;
  height: 8px;
  box-shadow: 0 0 0 4px color-mix(in srgb, currentColor 22%, transparent);
}
.plot {
  cursor: crosshair;
  touch-action: pan-y;
  position: relative;
  height: 48px;
}
svg {
  height: 100%;
  overflow: visible;
}
.large {
  padding-left: 45px;
}
.scale {
  white-space: nowrap;
  width: max-content;
  text-align: right;
  position: absolute;
  inset: 0 calc(100% + 10px) 0 auto;
  display: flex;
  flex-direction: column;
  justify-content: space-between;
  font-size: 12px;
  color: var(--soft);
}
.large .plot {
  height: 166px;
  background: linear-gradient(var(--line), var(--line)) center/100% 1px no-repeat;
  border-block: 1px solid var(--line);
  --line: #ffffff1a;
}
i {
  position: absolute;
  width: 10px;
  height: 10px;
  border-radius: 50%;
  background: currentColor;
  box-shadow: 0 0 0 6px color-mix(in srgb, currentColor 18%, transparent);
  transform: translate(-50%, -50%);
}
.axis {
  display: flex;
  justify-content: space-between;
  color: var(--soft);
  font-size: 13px;
  margin-top: 10px;
}
@media (max-width: 850px) {
  .large {
    padding-left: 35px;
  }
  .scale {
    font-size: 10px;
    right: calc(100% + 6px);
  }
  .large .plot {
    height: 100px;
  }
  .plot {
    height: 32px;
  }
  .axis {
    font-size: 11px;
  }
}
</style>
