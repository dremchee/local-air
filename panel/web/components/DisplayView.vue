<script setup lang="ts">
import { Sun, SunDim } from '@lucide/vue';
import { computed, ref } from 'vue';

import { copy } from '../api';
import { groups, useGroupDraft } from '../groups';
import { useStation } from '../station';
import { minutes, timeString } from '../time';
import SaveActions from './SaveActions.vue';
import SettingsLink from './SettingsLink.vue';

const props = defineProps<{ group?: keyof typeof groups }>();
const page = computed(() => props.group ?? 'display');
const { words, busy, saved, save, language } = useStation();
function draft(profile = saved.value.display) {
  const d = copy(profile);
  const { automatic, manual, percent, night, adapter_min, battery_min, units } = d;
  return {
    wrap: d.wrap,
    effect: d.effect,
    automatic,
    manual,
    percent,
    night,
    adapter_min,
    battery_min,
    units,
    from: timeString(d.from),
    to: timeString(d.to),
  };
}
const display = ref(draft());
const { dirty, pending, undo } = useGroupDraft(page, display, draft, {
  display: ['automatic', 'manual', 'percent'],
  'display/sleep': ['night', 'adapter_min', 'battery_min', 'from', 'to'],
  'display/navigation': ['wrap', 'effect'],
  'display/units': ['units'],
});
const brightnessFill = computed(() => ({ '--fill': (100 * (display.value.manual - 20)) / 980 + '%' }));
const percent = computed(() => Math.round(display.value.manual / 10) + ' %');
function submitDisplay() {
  if (busy.value || !dirty(page.value)) return;
  const d = pending.value;
  return save('display', {
    before: saved.value.display,
    after: { ...saved.value.display, ...d, from: minutes(d.from), to: minutes(d.to) },
  });
}
</script>
<template>
  <form :key="page" class="page-enter" id="display" @submit.prevent="submitDisplay">
    <h2>{{ page === 'display' ? words.WebDisplay : words[groups[page]] }}</h2>
    <template v-if="page === 'display'">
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
      <SettingsLink to="screen" />
      <SettingsLink to="display/sleep" :dirty="dirty('display/sleep')" />
      <SettingsLink to="display/navigation" :dirty="dirty('display/navigation')" />
      <SettingsLink to="display/units" :dirty="dirty('display/units')" />
    </template>
    <fieldset v-else-if="page === 'display/sleep'" :disabled="busy">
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
    <fieldset v-else-if="page === 'display/navigation'" :disabled="busy">
      <label class="toggle">
        <span>{{ words.WrapAround }}</span>
        <input type="checkbox" name="wrap" role="switch" v-model="display.wrap" />
      </label>
      <label class="choice">
        <span>{{ words.TurnEffect }}</span>
        <select name="effect" v-model.number="display.effect">
          <option v-for="(label, i) in language.effects" :key="i" :value="i">{{ label }}</option>
        </select>
      </label>
    </fieldset>
    <fieldset v-else-if="page === 'display/units'" :disabled="busy">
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
    <SaveActions :dirty="dirty(page)" @undo="undo()" />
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
fieldset + .settings-link {
  margin-top: 24px;
}
</style>
