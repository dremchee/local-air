<script setup lang="ts">
import { Sun, SunDim } from '@lucide/vue';
import { computed, ref, watch } from 'vue';

import { changed, copy } from '../api';
import { useStation } from '../station';
import SaveActions from './SaveActions.vue';
import SaverSettings from './SaverSettings.vue';

const { words, busy, operation, saved, save, run, language } = useStation();
const two = (n: number) => String(n).padStart(2, '0');
const timeString = (n: number) => two(Math.floor(n / 60)) + ':' + two(n % 60);
const minutes = (text: string) => Number(text.slice(0, 2)) * 60 + Number(text.slice(3));
function draft() {
  const d = copy(saved.value.display);
  // The stored profile omits defaults for compatibility with earlier firmware.
  d.saver_options.grid ??= language.value.defaultGrid;
  d.saver_options.date ??= false;
  d.saver_options.full_clock_delay ??= language.value.defaultFullClock;
  return { ...d, from: timeString(d.from), to: timeString(d.to) };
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
          <SunDim class="icon" aria-hidden="true" />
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
          <Sun class="icon" aria-hidden="true" />
        </span>
      </label>
      <label class="toggle">
        <span>{{ words.BatteryPercent }}</span>
        <input name="percent" v-model="display.percent" type="checkbox" role="switch" />
      </label>
    </fieldset>
    <div class="heading saver-heading">
      <h3>{{ words.ScreenSaver }}</h3>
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
    <fieldset class="saver-options" :disabled="busy">
      <label class="choice">
        <span>{{ words.StartAfter }}</span>
        <select name="saver_min" v-model.number="display.saver_min">
          <option v-for="delay in language.saverDelays" :key="delay" :value="delay">
            {{ delay === 99999 ? words.Never : delay + ' ' + words.MinuteShort }}
          </option>
        </select>
      </label>
      <label class="choice style wide">
        <span>{{ words.SaverStyle }}</span>
        <select name="saver" v-model="display.saver">
          <option v-if="saved.display.saver === null" :value="null">{{ words.AddOns }}</option>
          <option :value="3">{{ words.Eyes }}</option>
          <option :value="0">{{ words.AnalogClock }}</option>
          <option :value="2">{{ words.FlipClockWithReadings }}</option>
          <option :value="1">{{ words.FlipClock }}</option>
        </select>
      </label>
      <SaverSettings v-model="display.saver_options" :kind="display.saver" :hidden="display.hidden_cards" />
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
.saver-heading {
  margin: 20px 0 12px;
}
.saver-heading h3 {
  margin: 0;
}
.saver-heading button {
  min-height: 40px;
  padding-inline: 16px;
}
.saver-options :deep(.choice select) {
  width: min(52%, 210px);
}
.saver-options .style select {
  width: min(78%, 340px);
}
@media (max-width: 550px) {
  .saver-options :deep(.wide) {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
  }
  .saver-options :deep(.wide select) {
    width: 100%;
    font-size: 0.92rem;
    padding-left: 9px;
  }
}
@media (max-width: 820px) {
  #display > h2 {
    display: none;
  }
}
</style>
