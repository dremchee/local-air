<script setup lang="ts">
import { ChevronLeft, ChevronRight, MapPin } from '@lucide/vue';
import { computed, onMounted, shallowRef, useTemplateRef } from 'vue';

import { request } from '../api';
import { useStation } from '../station';
import type { Forecast } from '../types';
import { weatherIcon } from '../weather';
import DataLoader from './DataLoader.vue';
import ModalDialog from './ModalDialog.vue';

const emit = defineEmits<{ close: [] }>();
const { words, failure } = useStation();
const data = shallowRef<Forecast | null>();
const current = computed(() => data.value?.hourly[0]);
const strip = useTemplateRef<HTMLDivElement>('strip');
const first = shallowRef(true);
const last = shallowRef(false);
function edges() {
  const el = strip.value;
  if (!el) return;
  first.value = el.scrollLeft < 1;
  last.value = el.scrollLeft + el.clientWidth >= el.scrollWidth - 1;
}
function step(n: number) {
  const el = strip.value;
  if (!el?.firstElementChild) return;
  const slot = el.firstElementChild.clientWidth;
  el.scrollBy({ left: n * Math.max(1, Math.floor(el.clientWidth / slot)) * slot });
}
async function load() {
  data.value = undefined;
  try {
    data.value = await request('forecast');
  } catch (e) {
    data.value = null;
    if (e === 401) failure(e);
  }
}
onMounted(load);

const days = computed(() => {
  const days = data.value?.daily ?? [];
  const low = Math.min(...days.map((d) => d.low));
  const high = Math.max(...days.map((d) => d.high));
  const span = Math.max(1, high - low);
  return days.map((d) => ({
    ...d,
    left: high === low ? '50%' : 'min(' + ((d.low - low) / span) * 100 + '%, 100% - 4px)',
    width: ((d.high - d.low) / span) * 100 + '%',
  }));
});
const hasAqi = computed(() => days.value.some((day) => day.aqiMin != null));
</script>
<template>
  <ModalDialog class="forecast" aria-labelledby="forecast-title" @close="emit('close')">
    <h3 id="forecast-title">{{ words.ForecastWeather }}</h3>
    <template v-if="data && current">
      <div class="current">
        <img v-if="weatherIcon(current.sky)" :src="weatherIcon(current.sky)" alt="" width="58" height="58" />
        <strong>{{ current.temp }}°</strong>
        <div>
          <b>{{ data.city }}</b>
          <div class="indices">
            <span v-if="current.aqi != null">AQI {{ current.aqi }}</span>
            <span v-if="data.uv != null">{{ words.ForecastUv }} {{ data.uv }}</span>
          </div>
        </div>
      </div>
      <template v-if="data.hourly.length > 1">
        <div class="hours-title">
          <b>{{ words.DayRange }}</b>
          <button type="button" :aria-label="words.Back" :disabled="first" @click="step(-1)">
            <ChevronLeft :size="18" />
          </button>
          <button type="button" :aria-label="words.Next" :disabled="last" @click="step(1)">
            <ChevronRight :size="18" />
          </button>
        </div>
        <div ref="strip" class="hours" tabindex="0" @scroll="edges">
          <div v-for="(hour, i) in data.hourly" :key="i">
            <span>{{ i ? hour.time : words.TempRhNow }}</span>
            <img v-if="weatherIcon(hour.sky)" :src="weatherIcon(hour.sky)" width="30" height="30" alt="" />
            <b>{{ hour.temp }}°</b>
            <small v-if="hour.aqi != null">AQI {{ hour.aqi }}</small>
          </div>
        </div>
      </template>
      <div class="days" :class="{ aqi: hasAqi }">
        <div v-for="(d, i) in days" :key="i" class="day">
          <span>{{ i ? d.date : words.Today }}</span>
          <div><img v-if="weatherIcon(d.sky)" :src="weatherIcon(d.sky)" alt="" width="28" height="28" /></div>
          <span>{{ d.low }}°</span>
          <div class="track"><i :style="{ left: d.left, width: d.width }" /></div>
          <b>{{ d.high }}°</b>
          <small v-if="hasAqi">{{ d.aqiMin == null ? '—' : 'AQI ' + d.aqiMin + '–' + d.aqiMax }}</small>
        </div>
      </div>
    </template>
    <DataLoader v-else-if="data === undefined" :label="words.ForecastLoading" />
    <template v-else>
      <p role="status">{{ data === null ? words.ForecastError : words.NoData }}</p>
      <button type="button" @click="load">{{ words.Retry }}</button>
    </template>
    <RouterLink to="/location" @click="emit('close')">
      <MapPin :size="16" />
      {{ words.Location }}
    </RouterLink>
  </ModalDialog>
</template>
<style scoped>
.forecast {
  width: min(664px, 95vw);
  background: var(--card);
  font-variant-numeric: tabular-nums;
}
.current,
.indices,
.hours-title,
a {
  display: flex;
  align-items: center;
  gap: 14px;
}
.current {
  padding: 18px 0 24px;
  overflow-wrap: anywhere;
}
.current strong {
  font-size: 44px;
  font-weight: 500;
  letter-spacing: -0.04em;
}
.current b {
  font-size: 19px;
}
.indices,
small,
.hours span,
.day > span:nth-child(3) {
  color: var(--soft);
  font-size: 14px;
}
.indices {
  margin-top: 4px;
  flex-wrap: wrap;
  gap: 4px 14px;
}
.hours-title {
  gap: 6px;
  margin-bottom: 12px;
}
.hours-title b {
  margin-right: auto;
}
.hours-title button {
  min-height: 34px;
  width: 34px;
  padding: 0;
  border-radius: 50%;
}
.hours {
  display: flex;
  overflow: auto;
  scrollbar-width: thin;
  scroll-snap-type: x proximity;
  padding: 14px 0;
  border-radius: 16px;
  background: var(--bg);
}
.hours > div {
  flex: 0 0 76px;
  display: grid;
  justify-items: center;
  gap: 9px;
  scroll-snap-align: start;
}
.hours b {
  font-size: 19px;
  font-weight: 500;
}
.days {
  margin-top: 18px;
}
.day {
  display: grid;
  grid-template-columns: 88px 32px 44px 1fr 44px;
  align-items: center;
  gap: 10px;
  padding-block: 10px;
  border-bottom: 1px solid var(--border);
}
.aqi .day {
  grid-template-columns: 88px 32px 44px 1fr 44px 98px;
}
.day > span:nth-child(3),
small {
  text-align: right;
}
.track {
  background: var(--border);
  height: 6px;
  border-radius: 6px;
  position: relative;
  overflow: hidden;
}
.track i {
  position: absolute;
  height: 100%;
  border-radius: 6px;
  min-width: 4px;
  background: linear-gradient(90deg, #78cefa, #76e3d3);
}
a {
  display: inline-flex;
  color: var(--ink);
  font-size: 14px;
  gap: 7px;
  text-decoration: none;
  padding-top: 20px;
}
a:hover {
  color: var(--green);
}
@media (prefers-reduced-motion: no-preference) {
  .hours {
    scroll-behavior: smooth;
  }
}
@media (max-width: 550px) {
  .forecast {
    padding: 17px;
  }
  .current {
    gap: 10px;
  }
  .current strong {
    font-size: 34px;
  }
  .current img {
    width: 42px;
  }
  .current b {
    font-size: 16px;
  }
  .day,
  .aqi .day {
    grid-template-columns: minmax(58px, 1fr) 28px 34px minmax(32px, 1fr) 35px;
    gap: 4px;
    font-size: 14px;
  }
  .day small {
    grid-column: 1/4;
    text-align: left;
    font-size: 12px;
  }
}
</style>
