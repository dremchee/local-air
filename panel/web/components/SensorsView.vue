<script setup lang="ts">
import { computed, ref, watch } from 'vue';

import { changed } from '../api';
import { useStation } from '../station';
import SaveActions from './SaveActions.vue';

const { words, busy, info, saved, save, metric, unit, language } = useStation();
function draft() {
  const s = saved.value.sensors;
  return {
    pm25: s.pm25,
    offsets: s.offsets.map((o, index) => ({
      index,
      value: o.milli / 1000,
      percent: o.percent,
      fixed: !language.value.sensors[index]?.percentOffset,
    })),
  };
}
const sensors = ref(draft());
function undo() {
  sensors.value = draft();
}
watch(() => saved.value.sensors, undo);
const sensorsDirty = computed(() => changed(sensors.value, draft()));
type Row = ReturnType<typeof draft>['offsets'][number];
const maximum = (row: Row) => (row.percent ? 100 : (language.value.sensors[row.index]?.offsetLimit ?? 0));
const minimum = (row: Row) => -maximum(row);
function submitSensors() {
  const offsets = sensors.value.offsets.map((o) => ({
    milli: Math.round(o.value * 1000),
    percent: o.percent,
  }));
  return save('sensors', { before: saved.value.sensors, after: { pm25: sensors.value.pm25, offsets } });
}
</script>
<template>
  <form id="sensors" @submit.prevent="submitSensors">
    <h2>{{ words.Sensors }}</h2>
    <fieldset :disabled="busy">
      <label class="toggle">
        <span>{{ words.EnablePm25 }}</span>
        <input type="checkbox" role="switch" v-model="sensors.pm25" :disabled="!info.pm25" />
      </label>
      <p class="hint" v-show="!info.pm25">{{ words.Pm25ControlUnavailable }}</p>
    </fieldset>
    <h3>{{ words.Offsets }}</h3>
    <fieldset :disabled="busy">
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
    <SaveActions :dirty="sensorsDirty" @undo="undo" />
    <details>
      <summary>{{ words.ResetSensors }}</summary>
      <p>{{ words.SensorResetUnsupported }}</p>
    </details>
  </form>
</template>

<style scoped>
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
@media (max-width: 820px) {
  #sensors > h2 {
    display: none;
  }
}
</style>
