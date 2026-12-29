<script setup lang="ts">
import { computed } from 'vue';

import { metrics } from '../metrics';
import { useStation } from '../station';
import type { SaverOptions } from '../types';

const props = defineProps<{ kind: number | null; hidden: boolean[] }>();
const options = defineModel<SaverOptions>({ required: true });
const { language, words } = useStation();
const dial = computed(() => {
  if (props.kind === 0) return options.value.analog;
  if (props.kind === 2) return options.value.flip;
  return null;
});
const reading = computed({
  get() {
    const index = options.value.reading;
    return index !== null && props.hidden[index] ? null : index;
  },
  set(value: number | null) {
    options.value.reading = value;
  },
});
</script>

<template>
  <div v-if="kind === 3" class="controls">
    <div class="choice">
      <span>{{ words.SaverGrid }}</span>
      <div class="segmented" role="group" :aria-label="words.SaverGrid">
        <button
          v-for="[key, label] in language.saverGrids"
          type="button"
          :key="key"
          :title="label"
          :aria-pressed="options.grid === key"
          @click="options.grid = key"
        >
          {{ label.split('·').at(-1)?.trim() }}
        </button>
      </div>
    </div>
    <label class="choice">
      <span>{{ words.SaverClock }}</span>
      <select name="clock" v-model="options.clock">
        <option v-for="[key, label] in language.saverClocks" :key="key" :value="key">{{ label }}</option>
      </select>
    </label>
    <label v-if="options.clock !== 'never'" class="toggle">
      <span>{{ words.Date }}</span>
      <input type="checkbox" role="switch" name="date" v-model="options.date" />
    </label>
    <label class="toggle">
      <span>{{ words.SaverWeather }}</span>
      <input type="checkbox" role="switch" name="weather" v-model="options.weather" />
    </label>
    <label class="choice">
      <span>{{ words.SaverReading }}</span>
      <select name="reading" v-model="reading">
        <template v-for="(sensor, i) in language.sensors" :key="sensor.key">
          <option v-if="!hidden[i]" :value="i">{{ sensor.name }}</option>
        </template>
        <option :value="null">{{ words.Disabled }}</option>
      </select>
    </label>
    <details>
      <summary>{{ words.WebReactions }}</summary>
      <div class="controls">
        <label class="toggle">
          <span>{{ words.SaverChanges }}</span>
          <input type="checkbox" role="switch" name="changes" v-model="options.changes" />
        </label>
        <label class="toggle">
          <span>{{ words.SaverShadow }}</span>
          <input type="checkbox" role="switch" name="shadow" v-model="options.shadow" />
        </label>
        <label class="choice">
          <span>{{ words.SaverSleep }}</span>
          <select name="sleep" v-model="options.sleep">
            <option v-for="[key, label] in language.saverSleep" :key="key" :value="key">{{ label }}</option>
          </select>
        </label>
        <template v-if="options.clock === 'always' && options.sleep !== 'never'">
          <label class="choice">
            <span>{{ words.SaverFullClock }}</span>
            <select name="full_clock_delay" v-model="options.full_clock_delay" aria-describedby="clock-hint">
              <option v-for="[key, label] in language.fullClockDelays" :key="key" :value="key">
                {{ label }}
              </option>
            </select>
          </label>
          <p id="clock-hint" class="hint">
            {{ options.full_clock_delay === 'never' ? words.SaverSmallClock : words.SaverAfterSleep }}
          </p>
        </template>
      </div>
    </details>
  </div>
  <div v-else-if="dial" class="controls">
    <label class="toggle">
      <span>{{ words.SaverWeather }}</span>
      <input
        type="checkbox"
        role="switch"
        name="weather"
        v-model="dial.hide_weather"
        :true-value="false"
        :false-value="true"
      />
    </label>
    <label v-for="(sensor, i) in language.sensors" :key="sensor.key" class="toggle">
      <span class="metric">
        <component :is="metrics[i].icon" :size="19" />
        {{ sensor.name }}
      </span>
      <input
        type="checkbox"
        role="switch"
        :name="sensor.key"
        v-model="dial.hidden[i]"
        :true-value="false"
        :false-value="true"
      />
    </label>
  </div>
</template>

<style scoped>
.controls {
  display: grid;
  gap: 18px;
}
details {
  border-top: 1px solid var(--border);
  background: none;
  border-radius: 0;
  padding: 0;
  margin: 6px 0;
}
summary {
  padding: 22px 0;
  margin: 0;
}
.segmented {
  width: min(54%, 234px);
  flex: none;
  background: var(--field);
}
.segmented button {
  padding: 0;
  font-size: clamp(12px, 1.15vw, 15px);
}
.segmented button[aria-pressed='true'] {
  background: var(--ink);
  color: var(--bg);
}
.metric {
  display: flex;
  align-items: center;
  gap: 12px;
}
.metric :deep(svg) {
  color: var(--soft);
}
@media (max-width: 355px) {
  .segmented button {
    font-size: 10px;
  }
}
</style>
