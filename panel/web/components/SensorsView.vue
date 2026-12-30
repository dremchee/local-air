<script setup lang="ts">
import { computed, ref } from 'vue';

import { copy } from '../api';
import { groups, useGroupDraft } from '../groups';
import { metrics } from '../metrics';
import { useStation } from '../station';
import { minutes, timeString } from '../time';
import SaveActions from './SaveActions.vue';
import SettingsLink from './SettingsLink.vue';

const props = defineProps<{ group?: keyof typeof groups }>();
const page = computed(() => props.group ?? 'sensors');
const { words, busy, info, run, operation, preview, saved, save, metric, unit, language } = useStation();
const calibrating = ref('');
function calibrate(sensor: string) {
  calibrating.value = sensor;
  return run('calibration', { sensor });
}
function draft() {
  const s = saved.value.sensors;
  return {
    ...copy(s),
    from: timeString(s.from),
    to: timeString(s.to),
    offsets: s.offsets.map((o, index) => ({
      index,
      value: o.milli / 1000,
      percent: o.percent,
      fixed: !language.value.sensors[index]?.percentOffset,
    })),
  };
}
const sensors = ref(draft());
const visibleCount = computed(() => sensors.value.hidden_cards.filter((h) => !h).length);
const { dirty, pending, undo } = useGroupDraft(page, sensors, draft, {
  'sensors/home': ['hidden_cards'],
  'sensors/pm25': ['pm25', 'night', 'interval', 'own_night', 'from', 'to'],
  'sensors/offsets': ['offsets'],
  'sensors/calibration': ['abc'],
});
type Row = ReturnType<typeof draft>['offsets'][number];
const maximum = (row: Row) => (row.percent ? 100 : (language.value.sensors[row.index]?.offsetLimit ?? 0));
const minimum = (row: Row) => -maximum(row);
function submitSensors() {
  if (busy.value || !dirty(page.value)) return;
  const offsets = pending.value.offsets.map((o) => ({
    milli: Math.round(o.value * 1000),
    percent: o.percent,
  }));
  return save('sensors', {
    before: saved.value.sensors,
    after: { ...pending.value, from: minutes(pending.value.from), to: minutes(pending.value.to), offsets },
  });
}
</script>
<template>
  <form :key="page" class="page-enter" id="sensors" @submit.prevent="submitSensors">
    <h2>{{ page === 'sensors' ? words.Sensors : words[groups[page]] }}</h2>
    <template v-if="page === 'sensors'">
      <SettingsLink to="sensors/home" :dirty="dirty('sensors/home')" />
      <SettingsLink to="sensors/pm25" :dirty="dirty('sensors/pm25')" />
      <SettingsLink to="sensors/offsets" :dirty="dirty('sensors/offsets')" />
      <SettingsLink to="sensors/calibration" :dirty="dirty('sensors/calibration')" />
    </template>
    <fieldset v-else-if="page === 'sensors/home'" :disabled="busy">
      <label v-for="(sensor, i) in language.sensors" :key="sensor.key" class="toggle">
        <span class="sensor-name">
          <component :is="metrics[i].icon" :color="metrics[i].color" :size="18" aria-hidden="true" />
          {{ metric(i) }}
        </span>
        <input
          type="checkbox"
          role="switch"
          :name="'home-' + sensor.key"
          v-model="sensors.hidden_cards[i]"
          :true-value="false"
          :false-value="true"
          :disabled="!sensors.hidden_cards[i] && visibleCount === 1"
        />
      </label>
    </fieldset>
    <fieldset v-else-if="page === 'sensors/pm25'" :disabled="busy">
      <label class="toggle">
        <span>{{ words.EnablePm25 }}</span>
        <input
          type="checkbox"
          role="switch"
          name="pm25"
          v-model="sensors.pm25"
          :disabled="!info.pm25 && !saved.sensors.pm25"
        />
      </label>
      <p class="hint" v-if="!info.pm25">{{ words.Pm25ControlUnavailable }}</p>
      <label v-if="sensors.pm25" class="toggle">
        <span>{{ words.Pm25MeasureAtNight }}</span>
        <input type="checkbox" role="switch" name="night" v-model="sensors.night" />
      </label>
      <template v-if="sensors.pm25 && sensors.night">
        <label class="choice">
          <span>{{ words.Pm25NightInterval }}</span>
          <select name="interval" v-model.number="sensors.interval">
            <option v-for="(option, i) in language.pm25Intervals" :value="i" :key="i">{{ option }}</option>
          </select>
        </label>
        <label class="toggle">
          <span>{{ words.Pm25ScreenNight }}</span>
          <input
            type="checkbox"
            role="switch"
            name="same"
            v-model="sensors.own_night"
            :true-value="false"
            :false-value="true"
          />
        </label>
        <div class="pair equal" v-if="sensors.own_night">
          <label>
            {{ words.NightFrom }}
            <input type="time" required name="from" v-model="sensors.from" />
          </label>
          <label>
            {{ words.NightUntil }}
            <input type="time" required name="to" v-model="sensors.to" />
          </label>
        </div>
        <p v-else class="hint">
          {{ timeString(saved.display.from) }} – {{ timeString(saved.display.to) }}
          <span v-if="!saved.display.night">· {{ words.Pm25ScreenNightOff }}</span>
        </p>
      </template>
    </fieldset>
    <fieldset v-else-if="page === 'sensors/offsets'" :disabled="busy">
      <template v-for="row in sensors.offsets" :key="row.index">
        <div class="offset">
          <label>
            <span>{{ metric(row.index) }}</span>
            <input
              type="number"
              step="0.001"
              required
              :min="minimum(row)"
              :max="maximum(row)"
              v-model.number="row.value"
            />
          </label>
          <select :aria-label="metric(row.index)" v-model="row.percent" :disabled="row.fixed">
            <option :value="false">{{ unit(row.index) }}</option>
            <option :value="true">%</option>
          </select>
        </div>
      </template>
      <p class="hint">{{ words.OffsetHint }}</p>
    </fieldset>
    <fieldset v-else-if="page === 'sensors/calibration'" :disabled="busy">
      <template v-if="sensors.abc !== null">
        <label class="toggle">
          <span>{{ words.Co2Abc }}</span>
          <input type="checkbox" role="switch" name="abc" v-model="sensors.abc" />
        </label>
        <p class="hint">{{ words.Co2AbcHint }}</p>
      </template>
      <template v-if="info.calibration.co2 || info.calibration.tvoc">
        <template v-for="(status, key) in info.calibration" :key="key">
          <div v-if="status" class="calibration">
            <div class="choice">
              <span>{{ key === 'co2' ? words.Co2Calibration : words.ResetTvoc }}</span>
              <button
                v-if="!preview"
                class="subtle"
                type="button"
                :disabled="dirty(page)"
                :aria-busy="operation === 'calibration' && calibrating === key"
                @click="calibrate(key)"
              >
                {{ words.WebOnDevice }}
              </button>
            </div>
            <p class="hint">{{ status }}</p>
          </div>
        </template>
        <p class="hint">{{ words.WebDeviceConfirm }}</p>
      </template>
      <p class="hint" v-else>{{ words.SensorResetUnsupported }}</p>
    </fieldset>
    <SaveActions
      v-if="page !== 'sensors' && (page !== 'sensors/calibration' || sensors.abc !== null)"
      :dirty="dirty(page)"
      @undo="undo"
    />
  </form>
</template>

<style scoped>
.sensor-name {
  display: flex;
  align-items: center;
  gap: 12px;
}
.calibration {
  border-top: 1px solid var(--border);
  padding-top: 16px;
}
.calibration .choice {
  cursor: default;
  margin-bottom: 8px;
}
.calibration button {
  flex: none;
}

.offset {
  display: grid;
  grid-template-columns: 1fr 160px;
  gap: 12px;
  align-items: end;
}
@media (max-width: 550px) {
  .offset {
    grid-template-columns: minmax(0, 1fr) 116px;
  }
}
</style>
