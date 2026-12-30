<script setup lang="ts">
import { computed, onMounted, onUnmounted, shallowRef, watch } from 'vue';

import { request } from '../api';
import { slotIndex } from '../history';
import type { Card } from '../readings';
import { useStation } from '../station';
import type { Period, Slot, Series as HistorySeries } from '../types';
import ChartStats from './ChartStats.vue';
import DataLoader from './DataLoader.vue';
import ModalDialog from './ModalDialog.vue';

const { chartSensor, animateOpen, liveCard, initialPeriod, initialSlot, cached, expires } = defineProps<{
  chartSensor: number;
  initialPeriod: Period;
  initialSlot: number | null;
  cached?: HistorySeries;
  expires: number;
  animateOpen: boolean;
  liveCard?: Card;
}>();
const emit = defineEmits<{ close: [] }>();
const { words, metric, failure, language } = useStation();

function columns(slots: Slot[]) {
  return slots.map(([label, tick, high, low]) => ({
    label,
    tick,
    high: high?.[0],
    low: low?.[0],
    style: high
      ? {
          '--top': `${(1000 - high[1]) / 10}%`,
          '--bottom': `${(low?.[1] ?? 0) / 10}%`,
          '--high': high[2],
          '--low': low?.[2] ?? high[2],
        }
      : {},
  }));
}

type Series = { slots: Slot[]; bars: ReturnType<typeof columns>; unit: string; until: number };
let timer: ReturnType<typeof setTimeout> | undefined;
let generation = 0;
const cache = new Map<Period, Series>();
const period = shallowRef<Period>(initialPeriod);
const animateChart = shallowRef(animateOpen);
const cursor = shallowRef(0);
const chartUnit = shallowRef('');
const chartState = shallowRef<'loading' | 'ready' | 'empty' | 'error'>('loading');
const chartSlots = shallowRef<Slot[]>([]);
let openingSlot = initialSlot;
const bars = shallowRef<Series['bars']>([]);
const selectedBar = computed(() => bars.value[cursor.value]);
const chartText = computed(() => {
  const bar = selectedBar.value;
  if (!bar) return '';
  const { label, high, low } = bar;
  const value = !high
    ? words.value.NoData
    : low
      ? words.value.WebMax + ' ' + high + ', ' + words.value.WebMin + ' ' + low + ' ' + chartUnit.value
      : high + ' ' + chartUnit.value;
  return label + ' · ' + value;
});
const axisLabels = computed(() =>
  bars.value.length
    ? [0, 1, 2, 3, 4].map((n) => bars.value[Math.round(((bars.value.length - 1) * n) / 4)].tick)
    : [],
);
function hover(event: PointerEvent) {
  if (event.pointerType === 'mouse' && !event.buttons) cursor.value = slotIndex(event, bars.value.length);
}
function cancel() {
  clearTimeout(timer);
  generation++;
}
function resume() {
  cancel();
  if (document.hidden) return;
  animateChart.value = false;
  cache.clear();
  void loadChart(period.value, true);
}
function changePeriod(event: MouseEvent) {
  const next = (event.currentTarget as HTMLButtonElement).value;
  if ((next === '24h' || next === '30d') && next !== period.value) {
    animateChart.value = event.detail > 0;
    void loadChart(next);
  }
}
onMounted(() => {
  // Opening the detail view should not reread the same archive snapshot.
  if (cached && cached.window === initialPeriod) {
    cache.set(initialPeriod, {
      slots: cached.slots,
      bars: columns(cached.slots),
      unit: cached.unit,
      until: expires,
    });
  }
  void loadChart(initialPeriod);
  document.addEventListener('visibilitychange', resume);
});
watch(language, resume);
onUnmounted(() => {
  cancel();
  document.removeEventListener('visibilitychange', resume);
});
async function loadChart(next: Period, refresh = false, attempt = 0) {
  cancel();
  const version = generation;
  const key = language.value.sensors[chartSensor]?.key;
  const current = () => version === generation;
  period.value = next;
  if (!refresh) {
    cursor.value = 0;
    chartState.value = 'loading';
    bars.value = [];
  }
  try {
    let series = cache.get(next);
    if (!series || series.until <= Date.now()) {
      const data = await request(`history/${next}/${key}`);
      if (!current()) return;
      if (data.pending) {
        if (attempt >= 3) throw new Error('History pending');
        timer = setTimeout(() => loadChart(next, refresh, attempt + 1), 2000);
        return;
      }
      if (data.sensor !== key || data.window !== next || data.slots.length !== (next === '24h' ? 96 : 30))
        throw new TypeError();
      series = {
        slots: data.slots,
        bars: columns(data.slots),
        unit: data.unit,
        until: Date.now() + data.next_ms + 1000,
      };
      cache.set(next, series);
    }
    const previous = refresh && cursor.value < bars.value.length - 1 ? selectedBar.value?.label : null;
    const kept = series.bars.findIndex((b) => b.label === previous);
    const last = series.bars.findLastIndex((b) => b.high);
    chartUnit.value = series.unit;
    chartSlots.value = series.slots;
    bars.value = series.bars;
    cursor.value =
      kept >= 0 ? kept : next === initialPeriod && openingSlot !== null ? openingSlot : Math.max(0, last);
    openingSlot = null;
    chartState.value = last < 0 ? 'empty' : 'ready';
    timer = setTimeout(() => loadChart(next, true), Math.max(1000, series.until - Date.now()));
  } catch (e) {
    if (!current()) return;
    if (e === 401) return failure(e);
    bars.value = [];
    chartState.value = 'error';
  }
}
</script>
<template>
  <ModalDialog
    aria-labelledby="chart-title"
    @close="emit('close')"
    :data-motion="animateChart"
    :data-enter="animateOpen"
  >
    <div class="top">
      <h3 id="chart-title">
        <span>{{ words.History + ' · ' + metric(chartSensor) }}</span>
      </h3>
      <span class="live" v-show="liveCard?.display">
        <span>{{ words.TempRhNow }}</span>
        <strong>{{ liveCard?.display }}</strong>
        <span>{{ liveCard?.unit }}</span>
      </span>
    </div>
    <div class="periods" :data-period="period">
      <button type="button" value="24h" :aria-pressed="period === '24h'" @click="changePeriod">
        {{ words.DayRange }}
      </button>
      <button type="button" value="30d" :aria-pressed="period === '30d'" @click="changePeriod">
        {{ words.MonthRange }}
      </button>
    </div>
    <div class="chart-body" :data-period="period">
      <DataLoader v-if="chartState === 'loading'" class="state" :label="words.HistoryLoading" />
      <div class="state" v-else-if="chartState !== 'ready'" role="status">
        <span v-show="chartState === 'empty'">{{ words.NoMeasurements }}</span>
        <span v-show="chartState === 'error'">{{ words.HistoryUnavailable }}</span>
        <button type="button" v-show="chartState === 'error'" class="subtle" @click="loadChart(period)">
          {{ words.Retry }}
        </button>
      </div>
      <div v-show="chartState === 'ready'">
        <div class="readout">
          <div class="date">{{ selectedBar?.label }}</div>
          <div class="numbers" v-show="selectedBar?.high">
            <span v-show="selectedBar?.low">{{ words.WebMax }}</span>
            <strong>{{ selectedBar?.high }}</strong>
            <span class="low" v-show="selectedBar?.low">{{ words.WebMin }}</span>
            <strong v-show="selectedBar?.low">{{ selectedBar?.low }}</strong>
            <span>{{ chartUnit }}</span>
          </div>
          <div class="numbers" v-show="!selectedBar?.high">{{ words.NoData }}</div>
        </div>
        <div class="plot">
          <Transition name="plot" :css="animateChart" appear>
            <div v-if="chartState === 'ready'" class="columns" :key="period" aria-hidden="true">
              <template v-for="(bar, i) in bars" :key="i">
                <div class="column" :class="cursor === i ? 'selected' : ''">
                  <span :style="bar.style" :class="bar.high ? 'bar' : 'gap'"></span>
                </div>
              </template>
            </div>
          </Transition>
          <input
            type="range"
            min="0"
            :max="period === '24h' ? 95 : 29"
            v-model.number="cursor"
            @pointermove="hover"
            :aria-label="words.History"
            :aria-valuetext="chartText"
          />
        </div>
        <div class="axis" aria-hidden="true">
          <template v-for="label in axisLabels" :key="label"><span>{{ label }}</span></template>
        </div>
        <ChartStats :slots="chartSlots" :unit="chartUnit" />
      </div>
    </div>
    <details>
      <summary>{{ words.MetricHelp }}</summary>
      <dl>
        <template v-for="band in liveCard?.scale" :key="band.range">
          <div :class="band.current ? 'selected' : ''" :style="{ '--tone': band.color }">
            <dt>{{ band.text }}</dt>
            <dd>{{ band.range + ' ' + liveCard?.unit }}</dd>
          </div>
        </template>
      </dl>
    </details>
  </ModalDialog>
</template>

<style scoped>
dialog {
  width: min(670px, 94vw);
  scrollbar-gutter: stable both-edges;
}
.top,
.live,
.numbers,
.axis,
dl div,
dt {
  display: flex;
  align-items: baseline;
}
.top,
.axis,
dl div {
  justify-content: space-between;
}
.top {
  padding-right: 40px;
  gap: 6px 12px;
  flex-wrap: wrap;
}
h3 {
  margin: 0;
}
.live {
  font-size: 0.94rem;
  color: var(--soft);
  gap: 5px;
}
.live strong {
  color: var(--ink);
}
.periods {
  position: relative;
  margin-top: 20px;
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  background: var(--field);
  border-radius: 14px;
  padding: 4px;
}
.periods::before {
  content: '';
  position: absolute;
  inset: 4px 50% 4px 4px;
  background: var(--accent);
  border-radius: 11px;
}
.periods[data-period='30d']::before {
  transform: translateX(100%);
}
.periods button {
  position: relative;
  background: transparent;
  padding: 6px;
  min-height: 40px;
  color: var(--soft);
}
.periods button[aria-pressed='true'] {
  color: var(--on-accent);
}
.chart-body {
  --height: clamp(120px, 22dvh, 185px);
  --foot: 8px;
  --step: calc(100% / 96);
  padding: 18px 0 0;
}
.chart-body[data-period='30d'] {
  --foot: 28px;
  --step: calc(100% / 30);
}
.state {
  display: grid;
  min-height: calc(111px + var(--height));
  place-content: center;
  justify-items: center;
  color: var(--soft);
  gap: 12px;
}
.readout {
  min-height: 82px;
  text-align: center;
  color: var(--soft);
  font-size: 0.94rem;
}
.numbers {
  min-height: 48px;
  align-items: baseline;
  justify-content: center;
  gap: 6px;
  flex-wrap: wrap;
}
.numbers strong {
  color: var(--ink);
  font-size: 2rem;
  font-weight: 570;
  letter-spacing: -0.035em;
}
.low {
  margin-left: 12px;
}
.plot {
  height: var(--height);
  position: relative;
  background: repeating-linear-gradient(to top, #ffffff12 0 1px, transparent 1px 25%);
}
.columns {
  display: flex;
  height: 100%;
  transform-origin: bottom;
  pointer-events: none;
}
.column {
  flex: 1;
  position: relative;
  margin-bottom: var(--foot);
}
.bar,
.gap {
  position: absolute;
  left: 16%;
  width: 68%;
  border-radius: 12px;
  opacity: 0.74;
}
.bar {
  top: var(--top);
  bottom: calc(var(--bottom) - var(--foot));
  background: color-mix(in srgb, var(--high), white 22%);
}
.gap {
  bottom: calc(0px - var(--foot));
  height: 4px;
  max-width: 5px;
  background: var(--soft);
}
[data-period='30d'] .bar {
  background: var(--field);
  border: 1px solid var(--control-border);
}
[data-period='30d'] .bar::before,
[data-period='30d'] .bar::after {
  content: '';
  position: absolute;
  left: 50%;
  transform: translateX(-50%);
  width: min(94%, 10px);
  aspect-ratio: 1;
  border-radius: 50%;
}
[data-period='30d'] .bar::before {
  top: 2px;
  background: color-mix(in srgb, var(--high), white 24%);
}
[data-period='30d'] .bar::after {
  bottom: 2px;
  background: color-mix(in srgb, var(--low), white 24%);
}
.column.selected span {
  opacity: 1;
  outline: 1.5px solid white;
  z-index: 1;
}
.column.selected::before {
  content: '';
  position: absolute;
  inset: 0 0 calc(0px - var(--foot));
  background: #ffffff19;
  border-radius: 8px;
}
.plot input {
  position: absolute;
  appearance: none;
  inset: 0;
  margin: 0;
  padding: 0;
  width: 100%;
  height: 100%;
  opacity: 0;
  cursor: crosshair;
  touch-action: pan-y;
}
.plot input::-webkit-slider-thumb {
  appearance: none;
  width: var(--step);
  height: 100%;
}
.plot input::-moz-range-thumb {
  width: var(--step);
  height: 100%;
}
.plot:has(:focus-visible) {
  outline: 2px solid var(--focus);
  outline-offset: 4px;
}
.axis {
  margin-top: 10px;
  font-size: 0.82rem;
  color: var(--soft);
}
details {
  background: var(--field);
  padding: 13px 16px;
  margin-top: 22px;
}
summary {
  margin: -13px -16px;
  padding: 13px 16px;
  font-size: 0.95rem;
}
dl {
  margin: 15px 0 0;
  font-size: 0.91rem;
  color: var(--soft);
}
dl div {
  padding: 9px 0;
  border-top: 1px solid var(--border);
  gap: 8px;
  overflow-wrap: anywhere;
}
dl .selected {
  color: var(--ink);
  font-weight: 650;
}
dt {
  gap: 8px;
}
dt::before {
  content: '';
  flex: none;
  width: 9px;
  height: 9px;
  border-radius: 50%;
  background: color-mix(in srgb, var(--tone), white 30%);
}
dd {
  margin: 0;
  text-align: right;
  flex: none;
}
@media (max-width: 550px) {
  dialog {
    padding: 18px 15px;
  }
  .numbers {
    font-size: 0.8rem;
    gap: 4px;
  }
  .numbers strong {
    font-size: 1.55rem;
  }
  .low {
    margin-left: 5px;
  }
  dl {
    font-size: 0.8rem;
  }
  dl div {
    flex-wrap: wrap;
  }
  .axis {
    font-size: 0.72rem;
  }
  .axis span:nth-of-type(even) {
    display: none;
  }
  .chart-body[data-period='30d'] {
    --foot: 22px;
  }
  [data-period='30d'] .bar {
    width: 82%;
    left: 9%;
  }
}
@media (prefers-reduced-motion: no-preference) {
  dialog[data-motion='true'] .plot-enter-active {
    transition:
      transform 240ms var(--ease-out),
      opacity 240ms var(--ease-out);
  }
  .plot-enter-from {
    opacity: 0;
    transform: translateY(6px) scaleY(0.88);
  }
  dialog[data-motion='true'] .periods::before {
    transition: transform 230ms var(--ease-out);
  }
}
</style>
