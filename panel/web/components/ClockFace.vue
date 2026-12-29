<script setup lang="ts">
import { computed, useId } from 'vue';

import { metrics } from '../metrics';
import { matrixClock, type PreviewTime } from '../previewClock';
import { useStation } from '../station';
import type { SaverOptions } from '../types';
import { weatherIcon } from '../weather';

const {
  kind,
  options,
  hidden,
  now,
  night = false,
  elapsed = 0,
} = defineProps<{
  kind: number;
  options: SaverOptions;
  hidden: boolean[];
  now: PreviewTime;
  night?: boolean;
  elapsed?: number;
}>();
const { info, saved, language, readings } = useStation();
const id = useId();

// Inline the display's artwork in app.js. The device only serves the app shell.
const art = import.meta.glob<string>(
  [
    '../../assets/savers/[0-9].svg',
    '../../assets/savers/{axis,background_content,clock_dial,hour_hand,minute_hand}.svg',
  ],
  { eager: true, query: '?inline', import: 'default' },
);
const sprite = (name: string) => art['../../assets/savers/' + name + '.svg'];
const grid = computed(() => (options.grid === 'large' ? 48 : options.grid === 'small' ? 72 : 60));
const dial = computed(() => (kind === 0 ? options.analog : kind === 2 ? options.flip : null));
const weather = computed(() =>
  (kind === 3 ? options.weather : !dial.value?.hide_weather) ? info.value.outside : null,
);
const sky = computed(() => weatherIcon(weather.value?.sky));
const reading = computed(() =>
  options.reading !== null && !hidden[options.reading] && readings.value[options.reading]?.display
    ? options.reading
    : null,
);
const sleepAt = computed(() =>
  night ? 0 : (language.value.sleepSeconds?.find(([k]) => k === options.sleep)?.[1] ?? Infinity),
);
const asleep = computed(() => options.sleep !== 'never' && elapsed >= sleepAt.value);
const clockVisible = computed(
  () => options.clock === 'always' || (options.clock === 'wake' && !asleep.value && elapsed < 7),
);
const digits = computed(() => (now ? now.h + ':' + now.m : null));
const clockReady = computed(() => {
  if (!asleep.value || options.clock !== 'always' || !digits.value || !language.value.clockDigits)
    return false;
  const delay = language.value.delaySeconds.find(
    ([k]) => k === (options.full_clock_delay ?? language.value.defaultFullClock),
  )?.[1];
  return delay != null && elapsed >= sleepAt.value + delay;
});
const full = computed(() => {
  if (!clockReady.value || !digits.value) return null;
  return matrixClock(
    digits.value,
    language.value.clockDigits,
    grid.value,
    !!options.date || !saved.value.regional.h24,
  );
});
const hasHeader = computed(() => weather.value || reading.value !== null || (clockVisible.value && now));
const sensors = computed(() => [0, 1, 2, 4, 3].filter((i) => !dial.value?.hidden[i]));
const climate = computed(() => sensors.value.filter((i) => i === 4 || i === 3));
function climateValue(i: number) {
  const value = readings.value[i]?.display;
  return value == null ? '—' : value + (i === 4 ? '°' : '%');
}
const labels = ['PM2.5', 'tVOC', 'CO₂', '%', '°'];
function color(i: number) {
  const r = readings.value[i];
  return r?.active != null ? r.bands[r.active]?.[1] : '#676a72';
}
</script>
<template>
  <svg
    viewBox="0 0 720 720"
    class="face"
    :class="{ night, dim: now && now.second % 2 === 1 }"
    aria-hidden="true"
    text-anchor="middle"
    fill="currentColor"
  >
    <template v-if="kind === 3">
      <defs>
        <pattern :id="id + 'cells'" :width="720 / grid" :height="720 / grid" patternUnits="userSpaceOnUse">
          <rect :width="720 / grid - 2" :height="720 / grid - 2" x="1" y="1" rx="2" fill="white" />
        </pattern>
        <mask :id="id + 'mask'"><rect width="720" height="720" :fill="'url(#' + id + 'cells)'" /></mask>
        <linearGradient :id="id + 'fade'" x2="0" y2="1">
          <stop stop-color="#101213" />
          <stop offset="1" stop-color="#101213" stop-opacity="0" />
        </linearGradient>
        <filter :id="id + 'glow'" x="-50%" y="-50%" width="200%" height="200%">
          <feGaussianBlur stdDeviation="13" />
        </filter>
        <g :id="id + 'eyes'">
          <rect x="126" y="-132" width="172" height="264" rx="86" />
          <rect x="426" y="-126" width="164" height="252" rx="82" />
        </g>
      </defs>
      <g :mask="'url(#' + id + 'mask)'">
        <rect width="720" height="720" fill="#1c1e1f" />
        <g v-if="full" class="matrix" :transform="'scale(' + 720 / grid + ')'">
          <path :d="full.path" />
          <path class="dots" :d="full.dots" />
        </g>
        <g v-else :transform="'translate(0 ' + (hasHeader ? 423 : 360) + ')'">
          <g
            v-if="asleep"
            class="sleeping"
            stroke="currentColor"
            stroke-width="24"
            fill="none"
            stroke-linecap="round"
          >
            <path d="M136 4 Q212 52 288 4 M436 4 Q508 52 580 4" />
          </g>
          <g v-else class="gaze">
            <g class="blink">
              <use :href="'#' + id + 'eyes'" :filter="'url(#' + id + 'glow)'" opacity=".7" />
              <use :href="'#' + id + 'eyes'" />
            </g>
          </g>
        </g>
      </g>
      <text v-if="full && now" x="360" y="528" font-size="32" fill="#abb0b2">
        {{ options.date ? now.caption : '' }} {{ saved.regional.h24 ? '' : now.hour < 12 ? 'am' : 'pm' }}
      </text>
      <template v-else-if="hasHeader && !full">
        <rect width="720" height="195" :fill="'url(#' + id + 'fade)'" />
        <image v-if="sky" :href="sky" x="30" y="50" width="52" height="52" />
        <text v-if="weather" x="94" y="87" font-size="32" text-anchor="start">{{ weather.temp }}</text>
        <g v-if="now && clockVisible">
          <text x="360" y="98" :font-size="saved.regional.h24 ? 64 : 48">
            <tspan>{{ now.h }}</tspan>
            <tspan class="dots">:</tspan>
            <tspan>{{ now.m }}{{ saved.regional.h24 ? '' : now.hour < 12 ? ' am' : ' pm' }}</tspan>
          </text>
          <text v-if="options.date" x="360" y="138" font-size="24" fill="#abb0b2">{{ now.caption }}</text>
        </g>
        <g v-if="reading !== null">
          <component :is="metrics[reading].icon" :color="color(reading)" x="490" y="53" :size="46" />
          <text
            x="546"
            y="87"
            :font-size="readings[reading].display!.length + readings[reading].unit.length > 8 ? 24 : 31"
            text-anchor="start"
          >
            {{ readings[reading].display }} {{ readings[reading].unit }}
          </text>
        </g>
      </template>
    </template>
    <template v-else-if="kind === 0">
      <image :href="sprite('clock_dial')" width="720" height="720" />
      <image v-if="sky" :href="sky" x="42" y="43" width="90" height="90" />
      <text v-if="weather" x="621" y="105" font-size="42">{{ weather.temp }}</text>
      <g
        v-for="(indexes, j) in [[0], [1], [2], climate]"
        :key="j"
        :transform="'translate(' + [360, 215, 505, 360][j] + ' ' + [215, 360, 360, 505][j] + ')'"
        dominant-baseline="central"
      >
        <template v-if="indexes.length && sensors.includes(indexes[0])">
          <g
            fill="none"
            stroke-width="5"
            stroke-dasharray="0 1"
            stroke-dashoffset="-0.5"
            stroke-linecap="round"
          >
            <path d="M-71 0a71 71 0 0 1 142 0" pathLength="18" :stroke="color(indexes[0])" />
            <path d="M-71 0a71 71 0 0 0 142 0" pathLength="18" :stroke="color(indexes.at(-1)!)" />
          </g>
          <template v-if="j !== 3">
            <text y="-17" font-size="23" fill="#aab3b5">{{ labels[indexes[0]] }}</text>
            <text y="16" font-size="30">{{ readings[indexes[0]]?.display ?? '—' }}</text>
          </template>
          <template v-else-if="climate.length === 2">
            <path d="M-50 0h100" stroke="#aab3b5" stroke-width="2" />
            <text y="-23" font-size="30">{{ climateValue(4) }}</text>
            <text y="23" font-size="30">{{ climateValue(3) }}</text>
          </template>
          <text v-else :font-size="climateValue(climate[0]).length > 5 ? 32 : 38">
            {{ climateValue(climate[0]) }}
          </text>
        </template>
      </g>
      <g v-if="now">
        <image
          :href="sprite('hour_hand')"
          width="720"
          height="720"
          :transform="'rotate(' + (now.hour * 30 + now.minute / 2) + ' 360 360)'"
        />
        <image
          :href="sprite('minute_hand')"
          width="720"
          height="720"
          :transform="'rotate(' + now.minute * 6 + ' 360 360)'"
        />
        <path
          class="seconds"
          d="M360 408V65"
          stroke="#ffb452"
          stroke-width="4"
          stroke-linecap="round"
          :transform="'rotate(' + now.second * 6 + ' 360 360)'"
        />
        <circle cx="360" cy="360" r="13" />
      </g>
      <text v-if="weather?.aqi != null" x="91" y="634" font-size="30">AQI {{ weather.aqi }}</text>
    </template>
    <template v-else>
      <g v-if="!dial?.hide_weather">
        <image v-if="sky" :href="sky" x="48" y="48" width="106" height="106" />
        <g fill="#aab3b5" font-size="24">
          <text x="282" y="70">{{ weather?.city.slice(0, 11) }}</text>
          <text x="438" y="70">AQI</text>
        </g>
        <g font-size="44">
          <text x="282" y="133">{{ weather?.temp ?? '—' }}</text>
          <text x="438" y="133">{{ weather?.aqi ?? '—' }}</text>
        </g>
      </g>
      <g v-for="(x, i) in [190, 530]" :key="x">
        <image
          :href="sprite('background_content')"
          :x="x - 156"
          y="209"
          width="312"
          height="302"
          preserveAspectRatio="none"
        />
        <template v-if="now">
          <image
            v-for="(digit, j) in i ? now.m : now.h"
            :key="j + '-' + digit"
            class="digit"
            :href="sprite(digit)"
            :x="x - 104 + 114 * Number(j)"
            y="265"
            width="94"
            height="190"
          />
        </template>
        <image :href="sprite('axis')" :x="x - 159" y="339" width="318" height="42" />
      </g>
      <g
        v-for="(s, i) in sensors"
        :key="s"
        :transform="'translate(' + (10 + (700 / sensors.length) * (i + 0.5)) + ' 0)'"
      >
        <text y="580" fill="#aab3b5" font-size="25">{{ s === 4 ? readings[s]?.unit : labels[s] }}</text>
        <circle v-if="kind === 1" cy="636" r="17" :fill="color(s)" />
        <template v-else>
          <text y="638" font-size="42">{{ readings[s]?.display ?? '—' }}</text>
          <rect x="-32" y="660" width="64" height="6" rx="3" :fill="color(s)" />
        </template>
      </g>
    </template>
    <g v-if="now && kind !== 3" :transform="kind === 0 ? 'translate(632 604)' : 'translate(619 68)'">
      <text font-size="24" fill="#aab3b5">{{ now.weekday }}</text>
      <text y="55" font-size="44">{{ now.day }}</text>
    </g>
  </svg>
</template>
<style scoped>
@media (prefers-reduced-motion: no-preference) {
  .dim .dots {
    opacity: 0.22;
  }
  .gaze {
    animation: gaze 12s ease-in-out infinite;
  }
  .blink {
    animation: blink 5.6s ease-in-out infinite;
  }
  .sleeping {
    animation: breathe 4s ease-in-out infinite;
  }
  .digit {
    transform-box: fill-box;
    transform-origin: center;
    animation: flip 280ms ease-out;
  }
  .matrix {
    animation: appear 360ms ease-out;
  }
  @keyframes gaze {
    0%,
    16%,
    40%,
    58%,
    91%,
    100% {
      transform: translate(0);
    }
    18%,
    26% {
      transform: translate(42px, -12px);
    }
    28%,
    38% {
      transform: translate(42px, 8px);
    }
    60%,
    76% {
      transform: translate(-36px, 12px);
    }
    78%,
    89% {
      transform: translate(-22px, -18px);
    }
  }
  @keyframes blink {
    0%,
    36%,
    40%,
    85%,
    89%,
    100% {
      transform: scaleY(1);
    }
    38%,
    87% {
      transform: scaleY(0.08);
    }
  }
  @keyframes breathe {
    50% {
      transform: translateY(7px);
    }
  }
  @keyframes flip {
    from {
      transform: scaleY(0.08);
      opacity: 0.2;
    }
  }
  @keyframes appear {
    from {
      opacity: 0;
    }
  }
}
@media (prefers-reduced-motion: reduce) {
  .seconds {
    display: none;
  }
}
.face.night {
  filter: brightness(0.58);
}
.face {
  display: block;
  width: 100%;
  aspect-ratio: 1;
  background: #101213;
  border-radius: 6%;
  border: 1px solid #50575a;
  color: #f7f8f8;
  font-family: Roboto, -apple-system, BlinkMacSystemFont, sans-serif;
  font-weight: 400;
}
</style>
