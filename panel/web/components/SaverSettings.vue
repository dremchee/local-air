<script setup lang="ts">
import { Settings } from '@lucide/vue';
import { computed } from 'vue';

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
  <details v-if="kind === 3 || dial" class="saver-settings">
    <summary>
      <Settings aria-hidden="true" :size="20" />
      {{ words.Settings }}
    </summary>
    <div v-if="kind === 3" class="controls">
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
      <label class="choice wide">
        <span>{{ words.SaverGrid }}</span>
        <select name="grid" v-model="options.grid">
          <option v-for="[key, label] in language.saverGrids" :key="key" :value="key">{{ label }}</option>
        </select>
      </label>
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
        <span>{{ sensor.name }}</span>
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
  </details>
</template>

<style scoped>
.saver-settings {
  padding: 0;
  margin: 0;
}
summary {
  margin: 0;
  padding: 6px 0;
  justify-content: flex-start;
  gap: 10px;
}
summary::after {
  margin-left: auto;
}
.controls {
  display: grid;
  gap: 18px;
  padding-top: 16px;
}
</style>
