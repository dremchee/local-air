<script setup lang="ts">
import { ChevronDown, ChevronRight, Cloud } from '@lucide/vue';
import { computed, shallowRef, watch, onMounted, onUnmounted } from 'vue';
import { useRouter } from 'vue-router';

import { request } from '../api';
import { hourlyChange, slotIndex, slotValue } from '../history';
import { metrics } from '../metrics';
import { makeCard } from '../readings';
import { useStation } from '../station';
import type { Period, Series } from '../types';
import { weatherIcon } from '../weather';
import ChartStats from './ChartStats.vue';
import DataLoader from './DataLoader.vue';
import ForecastDialog from './ForecastDialog.vue';
import HistoryBars from './HistoryBars.vue';
import HistoryDialog from './HistoryDialog.vue';
import TrendLine from './TrendLine.vue';
const { info, words, readings, feed, retryFeed, metric, language, tab, failure } = useStation();
const router = useRouter();
const forecast = shallowRef(false);
watch(tab, () => {
  forecast.value = false;
});
const outside = computed(() => info.value.outside);
const selected = shallowRef<number | null>(null);
const history = computed(() => tab.value === 'history');
const period = shallowRef<Period>('24h');
const series = shallowRef<Series[]>([]);
let expires = 0;
const cursor = shallowRef<number | null>(null);
const failed = shallowRef(false);
const loadingHistory = computed(() => feed.value === 'online' && !series.value.length && !failed.value);
const order = [2, 0, 1, 4, 3];
const preference = 'local-air.main-sensor';
function preferredSensor() {
  try {
    const key = localStorage.getItem(preference);
    return order.find((i) => language.value.sensors[i]?.key === key) ?? 2;
  } catch {
    return 2;
  }
}
const mainSensor = shallowRef(preferredSensor());
watch(mainSensor, (index) => {
  try {
    localStorage.setItem(preference, language.value.sensors[index].key);
  } catch {
    // The choice still works for this view without browser storage.
  }
});
const cards = computed(() => {
  if (!readings.value.length) return [];
  const first = mainSensor.value;
  const indices = history.value ? order : [first, ...order.filter((i) => i !== first)];
  return indices.map((i) => makeCard(readings.value[i], i));
});
const changes = computed(() => series.value.map((s) => hourlyChange(s.slots)));
const activeRow = shallowRef<number | null>(null);
const initialSlot = shallowRef<number | null>(null);
function openChart(sensor: number, event: MouseEvent) {
  // On touch, pointerleave can clear the hover before the click arrives.
  const plot = event.target instanceof Element ? event.target.closest('.bars, .plot') : null;
  initialSlot.value =
    plot && ticks.value.length ? slotIndex(event, ticks.value.length, history.value, plot) : null;
  selected.value = sensor;
  clearPoint();
}
function clearPoint() {
  cursor.value = null;
  activeRow.value = null;
}
const selectedCard = computed(() => cards.value.find((card) => card.index === selected.value));
const ticks = computed(() => series.value[0]?.slots ?? []);
const axis = computed(() =>
  ticks.value.length
    ? [0, 0.25, 0.5, 0.75, 1].map((n) => ticks.value[Math.round(n * (ticks.value.length - 1))][1])
    : [],
);
const pointed = computed(() => (cursor.value === null ? null : ticks.value[cursor.value]?.[0]));
const position = computed(() =>
  cursor.value === null ? null : ((cursor.value + 0.5) / ticks.value.length) * 100 + '%',
);
function value(index: number) {
  if (cursor.value === null) return readings.value[index]?.display ?? '—';
  const slot = series.value[index]?.slots[cursor.value];
  return slot ? (slotValue(slot) ?? '—') : '—';
}
let generation = 0;
let timer: ReturnType<typeof setTimeout>;
function cancel() {
  generation++;
  clearTimeout(timer);
}
async function load(attempt = 0) {
  cancel();
  const token = generation;
  if (document.hidden) return;
  failed.value = false;
  try {
    const result = await request(`history/${period.value}/all`);
    if (token !== generation) return;
    if (result.pending) {
      if (attempt >= 3) throw new Error('Pending history');
      timer = setTimeout(() => load(attempt + 1), 2000);
      return;
    }
    const list = result.charts;
    if (
      list.length !== language.value.sensors.length ||
      list.some(
        (item, i) =>
          item.window !== period.value ||
          item.sensor !== language.value.sensors[i].key ||
          item.slots.length !== (period.value === '24h' ? 96 : 30),
      )
    )
      throw new TypeError();
    series.value = list;
    clearPoint();
    const interval = Math.max(1000, list[0].next_ms + 1000);
    expires = Date.now() + interval;
    timer = setTimeout(() => load(), interval);
  } catch (error) {
    if (token !== generation) return;
    if (error === 401) return failure(error);
    series.value = [];
    clearPoint();
    failed.value = true;
  }
}
function refresh() {
  void load();
}
watch([period, language], () => {
  series.value = [];
  clearPoint();
  refresh();
});
watch(tab, () => {
  selected.value = null;
  clearPoint();
});
onMounted(() => {
  refresh();
  document.addEventListener('visibilitychange', refresh);
});
onUnmounted(() => {
  cancel();
  document.removeEventListener('visibilitychange', refresh);
});
function point(e: PointerEvent, index: number) {
  if (!ticks.value.length || (e.pointerType === 'touch' && !e.buttons)) return;
  activeRow.value = index;
  cursor.value = slotIndex(e, ticks.value.length);
}
</script>
<template>
  <ForecastDialog v-if="forecast" @close="forecast = false" />
  <section :id="history ? 'history' : 'overview'">
    <div class="heading">
      <h2>{{ history ? words.History : words.WebIndoorAir }}</h2>
      <button
        type="button"
        v-if="!history"
        class="weather"
        :title="outside ? words.ForecastWeather : words.Location"
        @click="outside ? (forecast = true) : router.push('/location')"
      >
        <img
          v-if="weatherIcon(outside?.sky)"
          :src="weatherIcon(outside?.sky)"
          alt=""
          width="34"
          height="34"
        />
        <Cloud v-else :size="22" aria-hidden="true" />
        <template v-if="outside">
          <b>{{ outside.temp }}</b>
          <span class="city" :title="outside.city">{{ outside.city }}</span>
          <span v-if="outside.aqi != null" class="aqi">
            AQI
            <span>{{ outside.aqi }}</span>
          </span>
        </template>
        <span v-else class="city">{{ words.SaverWeather }} · {{ words.NoData }}</span>
        <ChevronRight :size="16" aria-hidden="true" />
      </button>
      <div class="segmented">
        <button
          type="button"
          :aria-pressed="period === '24h'"
          :aria-busy="loadingHistory && period === '24h'"
          @click="period = '24h'"
        >
          {{ words.DayRange }}
        </button>
        <button
          type="button"
          :aria-pressed="period === '30d'"
          :aria-busy="loadingHistory && period === '30d'"
          @click="period = '30d'"
        >
          {{ words.MonthRange }}
        </button>
      </div>
    </div>
    <div class="unavailable" v-if="feed === 'offline' || failed" role="status">
      {{ feed === 'offline' ? words.WebError : words.HistoryUnavailable }}
      <button type="button" class="subtle" @click="feed === 'offline' ? retryFeed() : refresh()">
        {{ words.Retry }}
      </button>
    </div>
    <DataLoader v-if="!feed" />
    <div v-if="history && cards.length" class="chart-head">
      <span>{{ words.WebMetric }}</span>
      <span>{{ pointed ?? words.TempRhNow }}</span>
      <span class="axis"><span v-for="(label, i) in axis" :key="i">{{ label }}</span></span>
    </div>
    <div
      class="readings"
      :class="{ comparison: history }"
      @pointerleave="clearPoint"
      @pointercancel="clearPoint"
    >
      <div
        v-for="card in cards"
        :key="card.index"
        class="tile"
        :class="{ hero: !history && card.index === mainSensor }"
        :style="{ '--tone': metrics[card.index].color }"
        :data-sensor="card.index"
        @click="openChart(card.index, $event)"
        @keydown.esc="clearPoint"
      >
        <span class="name">
          <component :is="metrics[card.index].icon" :size="21" aria-hidden="true" />
          <label v-if="!history && card.index === mainSensor" class="main-picker" @click.stop>
            {{ metric(card.index) }}
            <ChevronDown :size="18" aria-hidden="true" />
            <select v-model.number="mainSensor" :aria-label="words.WebMainMetric">
              <option v-for="i in order" :value="i" :key="i">{{ metric(i) }}</option>
            </select>
          </label>
          <template v-else>{{ metric(card.index) }}</template>
        </span>
        <button
          type="button"
          class="value"
          aria-haspopup="dialog"
          :aria-label="[words.History, metric(card.index), value(card.index), card.unit].join(' ')"
        >
          <strong>{{ value(card.index) }}</strong>
          {{ cursor !== null ? series[card.index]?.unit : card.unit }}
        </button>
        <span
          class="caption"
          :style="{ '--rating': card.scale.find((band) => band.current)?.color ?? 'var(--soft)' }"
        >
          <template v-if="cursor === null">{{ card.label }}</template>
          <template v-else>{{ words.TempRhNow }} {{ card.display ?? '—' }} {{ card.unit }}</template>
        </span>
        <span class="change" v-if="!history && changes[card.index] != null">
          <b>
            {{ changes[card.index] }}
            {{
              language.sensors[card.index].key === 'humidity'
                ? language.sensors[card.index].offsetUnit
                : series[card.index].unit
            }}
          </b>
          {{ words.WebHourChange }}
        </span>
        <ChevronRight v-if="!history && card.index === mainSensor" class="arrow" :size="18" />
        <span v-if="!series[card.index]?.slots.some((slot) => slot[2])" class="empty">
          {{ series.length ? words.NoMeasurements : '' }}
        </span>
        <HistoryBars
          v-else-if="history"
          :slots="series[card.index].slots"
          :unit="series[card.index].unit"
          :index="activeRow === card.index ? cursor : null"
          @pointermove="point($event, card.index)"
          @pointerdown="point($event, card.index)"
          @pointerleave="clearPoint"
        />
        <TrendLine v-else :data="series[card.index]" :large="card.index === mainSensor" />
        <ChartStats
          v-if="history && series[card.index]"
          compact
          :slots="series[card.index].slots"
          :unit="series[card.index].unit"
        />
        <span v-if="position" class="guide" :style="{ marginLeft: position }" aria-hidden="true" />
      </div>
    </div>
    <HistoryDialog
      v-if="selected !== null"
      :chart-sensor="selected"
      :initial-period="period"
      :initial-slot="initialSlot"
      :cached="series[selected]"
      :expires="expires"
      :live-card="selectedCard"
      :animate-open="true"
      @close="selected = null"
    />
  </section>
</template>
<style scoped>
#overview .heading {
  display: grid;
  grid-template-columns: fit-content(41%) minmax(0, 1fr) auto;
  gap: clamp(16px, 2.4vw, 32px);
}
.weather {
  display: inline-flex;
  align-items: center;
  justify-self: start;
  gap: 10px;
  min-width: 0;
  max-width: 100%;
  min-height: 46px;
  border-radius: 14px;
  padding: 6px 12px;
  color: var(--ink);
  text-decoration: none;
  background: var(--card);
  transition: background 150ms var(--ease-out);
}
.weather:hover {
  background: var(--row);
}
.weather img,
.weather svg {
  flex: none;
}
.weather svg:last-child {
  color: var(--soft);
}
.weather b {
  font-weight: 500;
  font-size: 20px;
  letter-spacing: -0.03em;
}
.weather .city {
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}
.weather .aqi {
  white-space: nowrap;
  font-size: 15px;
  color: var(--soft);
  padding-left: 12px;
  border-left: 1px solid var(--border);
}
.weather .aqi span {
  color: var(--ink);
}
@media (max-width: 900px) {
  #overview .heading h2 {
    font-size: clamp(24px, 3.8vw, 34px);
  }
  .weather {
    gap: 8px;
  }
  #overview .segmented button {
    min-width: 0;
  }
}
@media (max-width: 740px) {
  #overview .heading {
    grid-template-columns: 1fr auto;
    gap: 14px 8px;
  }
  .weather {
    grid-column: 1/-1;
    grid-row: 2;
    justify-self: stretch;
    padding: 9px 14px;
    gap: 12px;
  }
  .weather .city {
    margin-right: auto;
  }
  .weather .aqi {
    border: 0;
    padding: 0;
  }
}
@media (max-width: 480px) {
  #overview .heading h2 {
    font-size: clamp(18px, 5.25vw, 24px);
  }
  #overview .segmented button {
    font-size: 14px;
  }
  .weather {
    gap: 9px;
    padding-inline: 12px;
  }
}
@media (max-width: 355px) {
  #overview .segmented button {
    font-size: 13px;
    padding-inline: 5px;
  }
}
.heading {
  margin-bottom: 38px;
}
.segmented button {
  min-width: 110px;
}
.unavailable {
  display: flex;
  gap: 14px;
  align-items: center;
  margin-bottom: 16px;
}
.readings {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 20px;
}
.tile {
  cursor: pointer;
  color: var(--ink);
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  justify-items: start;
  text-align: left;
  background: var(--card);
  border-radius: 24px;
  padding: 24px;
  gap: 12px;
  font-weight: 400;
  line-height: 1.26;
  overflow-wrap: anywhere;
}
.readings:not(.comparison) .tile:hover {
  box-shadow: inset 0 0 0 1px #ffffff18;
}
.name {
  font-size: 17px;
  display: flex;
  align-items: center;
  gap: 10px;
}
.name svg,
.trend {
  color: var(--tone);
}
.value,
.caption,
.empty,
.arrow,
.chart-head {
  color: var(--soft);
}
.value {
  font-size: 16px;
  min-height: 0;
  display: block;
  text-align: inherit;
  background: none;
  padding: 0;
  line-height: inherit;
}
.main-picker {
  color: inherit;
  font: inherit;
  position: relative;
  display: flex;
  align-items: center;
  gap: 8px;
  min-height: 34px;
  border-radius: 9px;
  padding-inline: 7px;
  margin-left: -7px;
}
.main-picker:hover {
  background: #ffffff0c;
}
.main-picker:focus-within {
  outline: 1px solid var(--soft);
}
.main-picker select {
  position: absolute;
  inset: 0;
  opacity: 0;
  height: 100%;
  margin: 0;
}
.hero .name .main-picker svg {
  width: 18px;
  height: 18px;
  color: var(--soft);
}
.change {
  color: var(--soft);
  font-size: 14px;
}
.change b {
  font-weight: 450;
  color: var(--tone);
  margin-right: 3px;
}
.hero .change {
  font-size: 16px;
}
.tile:not(.hero) .trend {
  align-self: end;
}
.comparison .stats {
  grid-column: 3;
  margin-top: 6px;
}

strong {
  font-size: 46px;
  color: var(--ink);
  font-weight: 400;
  letter-spacing: -0.04em;
  margin-right: 5px;
}
.caption,
.empty {
  font-size: 15px;
}
.trend {
  margin-top: 5px;
}
.hero {
  position: relative;
  grid-column: 1/-1;
  grid-template-columns: 35% minmax(0, 1fr);
  padding: 44px 50px 44px 42px;
  min-height: 294px;
  background: color-mix(in srgb, var(--tone) 10%, var(--bg));
  border-radius: 30px;
}
.hero .name {
  font-size: 21px;
}
.hero .name svg {
  width: 26px;
  height: 26px;
}
.hero .value {
  font-size: 25px;
  max-width: 100%;
  text-wrap: balance;
}
.hero strong {
  font-size: clamp(62px, 7vw, 94px);
}
.hero .caption {
  color: color-mix(in srgb, var(--rating) 66%, white);
  font-size: 18px;
}
.hero .caption::before {
  content: '';
  display: inline-block;
  width: 8px;
  height: 8px;
  background: currentColor;
  border-radius: 50%;
  margin: 0 9px 2px 0;
}
.hero .trend,
.hero .empty {
  grid-area: 1/2/5/3;
  margin: 0;
  justify-self: center;
}
.arrow {
  position: absolute;
  top: 20px;
  right: 20px;
}
.comparison {
  position: relative;
  grid-template-columns: 1fr;
  gap: 0;
}
.comparison .tile,
.chart-head {
  display: grid;
  grid-template-columns: 20% 19% minmax(0, 1fr);
  column-gap: 1%;
}
.guide {
  width: 1px;
  pointer-events: none;
  align-self: stretch;
  background: #ffffffd9;
  z-index: 1;
}
.comparison .tile,
.chart-head {
  row-gap: 2px;
  align-content: center;
  min-height: 103px;
  padding: 12px 0;
  background: none;
}
.comparison .tile {
  --inset: 16px;
  margin-inline: calc(-1 * var(--inset));
  padding-inline: var(--inset);
  border-radius: 16px;
}
.comparison .tile:hover {
  background: #ffffff08;
  filter: none;
}
.chart-head {
  min-height: 44px;
  font-size: 14px;
}
.axis {
  display: flex;
  justify-content: space-between;
}
.comparison .value {
  grid-area: 1/2/3/3;
}
.comparison strong {
  font-size: 32px;
}
.comparison .caption {
  margin-left: 31px;
  font-size: 13px;
}
.bars,
.guide,
.comparison .empty {
  grid-area: 1/3/3/4;
}
@media (max-width: 850px) {
  .heading {
    margin-bottom: 20px;
  }
  .segmented button {
    min-width: 0;
  }
  .readings:not(.comparison) {
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 12px;
  }
  .tile {
    border-radius: 18px;
    padding: 16px 14px;
    gap: 7px;
  }
  .hero {
    grid-template-columns: 1fr;
    padding: 20px;
    gap: 9px;
  }
  .hero .trend,
  .hero .empty {
    grid-area: auto;
    margin-top: 12px;
  }
  .name {
    font-size: 14px;
    gap: 6px;
  }
  .name svg {
    width: 18px;
  }
  .value,
  .caption,
  .empty {
    font-size: 12px;
  }
  strong {
    font-size: 30px;
  }
  .hero strong {
    font-size: 54px;
  }
  .hero .name,
  .hero .value {
    font-size: 18px;
  }
  .change {
    font-size: 12px;
  }
  .comparison .stats {
    grid-column: 1/-1;
  }
  .hero .change,
  .hero .caption {
    font-size: 14px;
  }
  .chart-head,
  .comparison .tile {
    grid-template-columns: 1fr auto;
    min-height: 0;
  }
  .chart-head > span:not(.axis) {
    display: none;
  }
  .axis {
    grid-column: 1/-1;
    font-size: 12px;
  }
  .comparison .tile {
    --inset: 8px;
  }
  .bars,
  .guide,
  .comparison .empty {
    grid-area: 3/1/4/-1;
    height: 44px;
    margin-top: 7px;
  }
  .comparison .value {
    grid-area: 1/2/3/3;
    max-width: 46vw;
    text-align: right;
  }
  .comparison .caption {
    margin-left: 24px;
    font-size: 12px;
  }
  .comparison strong {
    font-size: 25px;
  }
}
@media (max-width: 480px) {
  .heading h2 {
    font-size: 20px;
  }
  .heading {
    gap: 5px;
  }
  .segmented button {
    padding-inline: 7px;
  }
}
</style>
