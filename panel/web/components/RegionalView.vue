<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue';

import { changed, request } from '../api';
import { useStation } from '../station';
import SaveActions from './SaveActions.vue';

const { words, busy, operation, session, saved, info, language, perform, save, toast } = useStation();
const timeList = (text: string) => text.split(/[\s,]+/).filter(Boolean);
const regional = ref({ ...saved.value.regional });
const second = shallowRef(false);
const manualTime = shallowRef('');
const timeServers = shallowRef(saved.value.time.servers.join(', '));
const zoneLocked = computed(() => regional.value.automatic && !info.value.recover);
const canSetTime = computed(() => info.value.recover || (!regional.value.automatic && !!info.value.local));
function undo() {
  regional.value = { ...saved.value.regional };
  second.value = false;
  manualTime.value = '';
}
watch(
  () => saved.value.regional.locale,
  (locale, previous) => {
    if (regional.value.locale === previous) regional.value.locale = locale;
  },
);
const regionalDirty = computed(
  () =>
    (['locale', 'zone', 'automatic', 'h24'] as const).some(
      (key) => regional.value[key] !== saved.value.regional[key],
    ) || !!(canSetTime.value && manualTime.value),
);
const timeDirty = computed(() => changed(timeList(timeServers.value), saved.value.time.servers));
const timeDefaults = computed(() => saved.value.time.defaults.join(', '));
const timeDefaultsNote = computed(() => words.value.WebTimeServersDefault + ' ' + timeDefaults.value);
function resetTime() {
  timeServers.value = saved.value.time.servers.join(', ');
}
function submitTime() {
  return perform('time', async () => {
    const result = await request('time', {
      before: saved.value.time.servers,
      servers: timeList(timeServers.value),
    });
    saved.value.time = result.time;
    resetTime();
    toast.success('SettingsSaved');
  });
}
async function submitRegional() {
  const before = saved.value.regional;
  const { locale, zone, automatic, h24 } = regional.value;
  const local = canSetTime.value && manualTime.value ? manualTime.value.split(/[-T:]/).map(Number) : null;
  await save('regional', {
    before,
    after: { ...before, locale, zone, automatic, h24 },
    local,
    second: second.value,
  });
  if (session.value && before !== saved.value.regional) undo();
}
</script>
<template>
  <form id="regional" @submit.prevent="submitRegional">
    <h2>{{ words.Region }}</h2>
    <fieldset :disabled="busy">
      <label>
        <span>{{ words.Language }}</span>
        <select name="language" v-model="regional.locale">
          <option v-for="[id, label] in info.languages" :key="id" :value="id">{{ label }}</option>
        </select>
      </label>
    </fieldset>
    <h3>{{ words.DateTime }}</h3>
    <fieldset :disabled="busy">
      <label class="toggle">
        <span>{{ words.TimeFormat24 }}</span>
        <input type="checkbox" role="switch" v-model="regional.h24" />
      </label>
      <label class="toggle">
        <span>{{ words.SetAutomatically }}</span>
        <input type="checkbox" role="switch" v-model="regional.automatic" />
      </label>
      <label>
        <span>{{ words.TimeZone }}</span>
        <select name="zone" v-model="regional.zone" :disabled="zoneLocked">
          <option v-for="[id, label] in language.zones" :key="id" :value="id">
            {{ label + ' · ' + id }}
          </option>
        </select>
      </label>
      <div class="choice">
        <span>{{ words.DateTime }}</span>
        <output>{{ info.local || words.ClockWait }}</output>
      </div>
      <label v-show="canSetTime">
        <span>{{ words.RestoreClock }}</span>
        <input type="datetime-local" v-model="manualTime" :disabled="!canSetTime" />
      </label>
      <label class="toggle" v-show="manualTime">
        <span>{{ words.WebRepeatedTime }}</span>
        <input type="checkbox" role="switch" v-model="second" />
      </label>
      <p class="hint" v-show="info.recover">{{ words.ClockWarning }}</p>
    </fieldset>
    <SaveActions :dirty="regionalDirty" @undo="undo" />
  </form>
  <form id="time" v-if="saved.time" @submit.prevent="submitTime">
    <h3>{{ words.WebTimeServers }}</h3>
    <fieldset :disabled="busy">
      <label>
        <input
          type="text"
          v-model="timeServers"
          :aria-label="words.WebTimeServers"
          :placeholder="timeDefaults"
          autocomplete="off"
          autocapitalize="off"
          spellcheck="false"
        />
      </label>
      <p class="hint">{{ words.WebTimeServersHint }}</p>
      <p class="hint">{{ timeDefaultsNote }}</p>
    </fieldset>
    <div class="actions">
      <button type="button" class="undo" @click="resetTime" :disabled="!timeDirty || busy">
        {{ words.Cancel }}
      </button>
      <button type="submit" class="primary" :disabled="!timeDirty || busy" :aria-busy="operation === 'time'">
        {{ words.MqttApply }}
      </button>
    </div>
  </form>
</template>

<style scoped>
output {
  text-align: right;
}
@media (max-width: 820px) {
  form > h2 {
    display: none;
  }
}
</style>
