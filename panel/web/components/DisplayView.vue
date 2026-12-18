<script setup lang="ts">
import { computed, ref, watch } from 'vue';

import { changed, copy } from '../api';
import { useStation } from '../station';
import SaveActions from './SaveActions.vue';

const { words, busy, operation, saved, save, run, language } = useStation();
const two = (n: number) => String(n).padStart(2, '0');
const timeString = (n: number) => two(Math.floor(n / 60)) + ':' + two(n % 60);
const minutes = (text: string) => Number(text.slice(0, 2)) * 60 + Number(text.slice(3));
function draft() {
  const d = saved.value.display;
  return { ...copy(d), from: timeString(d.from), to: timeString(d.to) };
}
const display = ref(draft());
function undo() {
  display.value = draft();
}
watch(() => saved.value.display, undo);
const brightnessFill = computed(() => ({ '--fill': (100 * (display.value.manual - 20)) / 980 + '%' }));
const percent = computed(() => Math.round(display.value.manual / 10) + ' %');
const displayDirty = computed(() => changed(display.value, draft()));
function submitDisplay() {
  const d = display.value;
  return save('display', {
    before: saved.value.display,
    after: { ...d, from: minutes(d.from), to: minutes(d.to) },
  });
}
const previewSaver = () => run('preview', {});
</script>
<template>
  <form id="display" @submit.prevent="submitDisplay">
    <h2>{{ words.Screen }}</h2>
    <fieldset :disabled="busy">
      <label class="toggle">
        <span>{{ words.AutoBrightness }}</span>
        <input name="automatic" v-model="display.automatic" type="checkbox" role="switch" />
      </label>
      <label id="light" v-show="!display.automatic">
        <span>{{ words.Brightness }}</span>
        <output id="brightness">{{ percent }}</output>
        <span class="brightness-slider">
          <svg class="icon" viewBox="0 0 24 24" aria-hidden="true">
            <circle cx="12" cy="12" r="3.5" />
            <path d="M12 5.5V4.5M12 18.5v1M5.5 12h-1M18.5 12h1" />
            <path d="M7.4 7.4 6.7 6.7M16.6 7.4 17.3 6.7M7.4 16.6 6.7 17.3M16.6 16.6 17.3 17.3" />
          </svg>
          <input
            name="manual"
            v-model.number="display.manual"
            type="range"
            min="20"
            max="1000"
            :aria-label="words.Brightness"
            :aria-valuetext="percent"
            :style="brightnessFill"
          />
          <svg class="icon" viewBox="0 0 24 24" aria-hidden="true">
            <circle cx="12" cy="12" r="3.5" />
            <path d="M12 5.5V1.5M12 18.5v4M5.5 12h-4M18.5 12h4" />
            <path d="M7.4 7.4 4.6 4.6M16.6 7.4 19.4 4.6M7.4 16.6 4.6 19.4M16.6 16.6 19.4 19.4" />
          </svg>
        </span>
      </label>
      <label class="toggle">
        <span>{{ words.BatteryPercent }}</span>
        <input name="percent" v-model="display.percent" type="checkbox" role="switch" />
      </label>
    </fieldset>
    <h3>{{ words.ScreenSaver }}</h3>
    <fieldset :disabled="busy">
      <div class="saver-options">
        <select name="saver" :aria-label="words.ScreenSaver" v-model.number="display.saver">
          <option value="0">{{ words.AnalogClock }}</option>
          <option value="2">{{ words.FlipClockWithReadings }}</option>
          <option value="1">{{ words.FlipClock }}</option>
        </select>
        <button
          class="subtle"
          type="button"
          :disabled="displayDirty || busy"
          @click="previewSaver"
          :aria-busy="operation === 'preview'"
        >
          {{ words.Preview }}
        </button>
      </div>
      <label class="choice">
        <span>{{ words.StartAfter }}</span>
        <select name="saver_min" v-model.number="display.saver_min">
          <option v-for="delay in language.saverDelays" :key="delay" :value="delay">
            {{ delay === 99999 ? words.Never : delay + ' ' + words.MinuteShort }}
          </option>
        </select>
      </label>
    </fieldset>
    <h3>{{ words.AutoScreenOff }}</h3>
    <fieldset :disabled="busy">
      <label class="toggle">
        <span>{{ words.AtNight }}</span>
        <input v-model="display.night" type="checkbox" role="switch" />
      </label>
      <div class="pair times" v-show="display.night">
        <label>
          <span>{{ words.NightFrom }}</span>
          <input type="time" required v-model="display.from" :disabled="!display.night" />
        </label>
        <label>
          <span>{{ words.NightUntil }}</span>
          <input type="time" required v-model="display.to" :disabled="!display.night" />
        </label>
      </div>
      <label class="choice">
        <span>{{ words.PluggedIn }}</span>
        <select name="adapter_min" v-model.number="display.adapter_min">
          <option v-for="delay in language.offDelays" :key="delay" :value="delay">
            {{ delay === 99999 ? words.Never : delay + ' ' + words.MinuteShort }}
          </option>
        </select>
      </label>
      <label class="choice">
        <span>{{ words.OnBattery }}</span>
        <select name="battery_min" v-model.number="display.battery_min">
          <option v-for="delay in language.offDelays" :key="delay" :value="delay">
            {{ delay === 99999 ? words.Never : delay + ' ' + words.MinuteShort }}
          </option>
        </select>
      </label>
    </fieldset>
    <h3>{{ words.Units }}</h3>
    <fieldset :disabled="busy">
      <label>
        <span>{{ words.AirStandard }}</span>
        <select v-model="display.units.china">
          <option :value="false">{{ words.UsStandard }}</option>
          <option :value="true">{{ words.ChinaStandard }}</option>
        </select>
      </label>
      <p class="hint">{{ words.AirStandardNote }}</p>
      <label class="choice">
        <span>{{ words.Temperature }}</span>
        <select name="fahrenheit" v-model="display.units.fahrenheit">
          <option :value="false">°C</option>
          <option :value="true">°F</option>
        </select>
      </label>
      <label class="choice">
        TVOC
        <select name="tvoc" v-model="display.units.tvoc">
          <option value="Ppb">ppb</option>
          <option value="Ppm">ppm</option>
          <option value="MgM3">mg/m³</option>
        </select>
      </label>
    </fieldset>
    <SaveActions :dirty="displayDirty" @undo="undo" />
  </form>
</template>

<style scoped>
#light output {
  float: right;
}
.brightness-slider {
  display: flex;
  align-items: center;
  gap: 12px;
  margin-top: 6px;
  color: var(--ink);
}
.brightness-slider .icon {
  width: 24px;
  height: 24px;
}
input[type='range'] {
  appearance: none;
  flex: 1;
  height: 44px;
  margin: 0;
  padding: 0;
  background: transparent;
  --track: linear-gradient(to right, var(--ink) var(--fill), var(--field) var(--fill));
}
input[type='range']::-webkit-slider-runnable-track {
  background: var(--track);
  height: 6px;
  border-radius: 6px;
}
input[type='range']::-moz-range-track {
  background: var(--track);
  height: 6px;
  border-radius: 6px;
}
input[type='range']::-webkit-slider-thumb {
  appearance: none;
  width: 24px;
  height: 24px;
  margin-top: -9px;
  border-radius: 50%;
  background: white;
  box-shadow: 0 2px 6px #0004;
}
input[type='range']::-moz-range-thumb {
  width: 24px;
  height: 24px;
  border: none;
  border-radius: 50%;
  background: white;
  box-shadow: 0 2px 6px #0004;
}
.times {
  grid-template-columns: repeat(2, minmax(0, 1fr));
}
.saver-options {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
  align-items: center;
  gap: 12px;
}
.saver-options select {
  margin: 0;
}
@media (max-width: 550px) {
  #display select[name='saver'] {
    font-size: 0.92rem;
    padding-left: 9px;
  }
  .saver-options {
    grid-template-columns: minmax(0, 1fr);
  }
  .saver-options button {
    justify-self: start;
    min-height: 40px;
  }
}
@media (max-width: 820px) {
  #display > h2 {
    display: none;
  }
}
</style>
