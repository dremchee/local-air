<script setup lang="ts">
import { computed, ref, shallowRef, onDeactivated, watch } from 'vue';

import { request } from '../api';
import { useStation } from '../station';
import PasswordField from './PasswordField.vue';
import SaveActions from './SaveActions.vue';

const { words, busy, operation, session, saved, language, tab, save, perform, failure, toast, reloadAction } =
  useStation();
const savedLocation = computed(() =>
  saved.value.regional.place ? 'selected-place' : saved.value.regional.location || '',
);
const location = shallowRef(savedLocation.value);
const locations = computed(() => {
  const { cities, zones, locale } = language.value;
  const { place, location: id } = saved.value.regional;
  const list = zones
    .filter(([zone], i) => cities.includes(i) || (!place && zone === id))
    .sort((a, b) => a[1].localeCompare(b[1], locale));
  if (place) list.unshift(['selected-place', place[1]]);
  list.unshift(['', words.value.LocationUnset]);
  return list;
});
const locationDirty = computed(() => location.value !== savedLocation.value);
function undo() {
  location.value = savedLocation.value;
}
watch(savedLocation, undo);
function submitLocation() {
  const before = saved.value.regional;
  const after = { ...before };
  if (location.value !== 'selected-place') {
    after.location = location.value || null;
    delete after.place;
  }
  return save('regional', { before, after, local: null, second: false });
}
function weatherChoice(kind: string) {
  if (kind === 'local' || kind === 'json') return 'custom';
  return kind === 'open_meteo' ? 'open_meteo_direct' : kind;
}
function draft() {
  const w = saved.value.weather;
  return { ...w.fields, kind: weatherChoice(w.kind) };
}
const weather = ref(draft());
const weatherKey = shallowRef('');
const weatherUrl = shallowRef('');
const provider = computed(() => language.value.weatherProviders.find((p) => p.kind === weather.value.kind));
const weatherCity = computed(() => provider.value?.city);
const weatherKeyed = computed(() => provider.value?.keyed);
const weatherCurrentOnly = computed(() => provider.value?.currentOnly);
const weatherCityName = computed(() => saved.value.weather.city || words.value.WebWeatherNoCity);
const weatherSaved = computed(() =>
  saved.value.weather.saved.some((k) => weatherChoice(k) === weather.value.kind),
);
const weatherPlaceholder = computed(() => (weatherSaved.value ? words.value.WebWeatherKeep : 'https://…'));
const weatherActive = computed(() => weatherChoice(saved.value.weather.kind) === weather.value.kind);
function clearWeatherSecrets() {
  weatherUrl.value = '';
  weatherKey.value = '';
}
onDeactivated(clearWeatherSecrets);
function resetWeather() {
  weather.value = draft();
  clearWeatherSecrets();
}
function weatherEdit() {
  const { kind, ...fields } = weather.value;
  if (weatherKeyed.value) return { kind, api_key: weatherKey.value.trim() || null };
  if (kind !== 'custom') return { kind };
  const url = weatherUrl.value.trim() || null;
  if (fields.temperature?.trim()) return { kind: 'json', url, fields };
  if (Object.values(fields).some((v) => v?.trim())) return null;
  return { kind: 'local', url };
}
function submitWeather() {
  const current = saved.value.weather;
  const edit = weatherEdit();
  if (!edit) {
    toast.error('WebCheckFields');
    return;
  }
  const failed =
    edit.kind === 'json'
      ? 'WebWeatherFailed'
      : edit.kind === 'local'
        ? 'WebWeatherUrlFailed'
        : weatherKeyed.value
          ? 'WebWeatherKeyFailed'
          : 'ForecastError';
  return perform(
    'weather',
    async () => {
      const { ticket } = await request('weather', { revision: current.revision, ...edit });
      const deadline = Date.now() + 22000;
      while (Date.now() < deadline) {
        await new Promise((resolve) => setTimeout(resolve, 600));
        if (session.value?.weather !== current) return;
        const result = await request('weather/result', { ticket });
        if (session.value?.weather !== current) return;
        if (result.pending) continue;
        saved.value.weather = result.weather;
        resetWeather();
        toast.success('SettingsSaved');
        return;
      }
      if (tab.value === 'location') toast.error('WebError', reloadAction());
    },
    (e) => {
      if (session.value?.weather !== current || (tab.value !== 'location' && e !== 401)) return;
      if (e === 422) toast.error(failed);
      else if (e === 424) toast.error('WebWeatherNoCity');
      else failure(e);
    },
  );
}
</script>
<template>
  <form id="location" @submit.prevent="submitLocation">
    <h2>{{ words.Location }}</h2>
    <fieldset :disabled="busy">
      <label>
        <span>{{ words.LocationPlace }}</span>
        <select name="location" v-model="location">
          <option v-for="[id, label] in locations" :key="id" :value="id">{{ label }}</option>
        </select>
      </label>
    </fieldset>
    <SaveActions :dirty="locationDirty" @undo="undo" />
  </form>
  <form id="weather" v-if="saved.weather" @submit.prevent="submitWeather">
    <h3>{{ words.WeatherProvider }}</h3>
    <fieldset :disabled="busy" autocapitalize="none" spellcheck="false">
      <label>
        <span>{{ words.WeatherProvider }}</span>
        <select name="weather_kind" v-model="weather.kind" @change="clearWeatherSecrets">
          <option v-for="provider in language.weatherProviders" :key="provider.kind" :value="provider.kind">
            {{ provider.label }}
          </option>
        </select>
      </label>
      <p class="hint" v-show="weatherActive">{{ words.WebWeatherActive }}</p>
      <div class="choice" v-show="weatherCity">
        <span>{{ words.LocationPlace }}</span>
        <output>{{ weatherCityName }}</output>
      </div>
      <label v-show="weatherKeyed">
        <span>{{ words.WeatherApiKey }}</span>
        <PasswordField
          autocomplete="new-password"
          maxlength="128"
          v-model="weatherKey"
          :required="weatherKeyed && !weatherSaved"
          :placeholder="weatherSaved ? words.WebWeatherKeepKey : ''"
        />
      </label>
      <p v-show="weatherKeyed">{{ words.WebWeatherKeyHint }}</p>
      <label v-show="weather.kind === 'custom'">
        <span>URL</span>
        <PasswordField
          inputmode="url"
          v-model="weatherUrl"
          autocomplete="new-password"
          maxlength="512"
          :required="weather.kind === 'custom' && !weatherSaved"
          :placeholder="weatherPlaceholder"
        />
      </label>
      <div class="fields" v-show="weather.kind === 'custom'">
        <p>{{ words.WebWeatherHint }}</p>
        <div class="pair equal">
          <label>
            <span>
              <span>{{ words.Temperature }}</span>
              (°C)
            </span>
            <input v-model="weather.temperature" maxlength="96" placeholder="current.temperature" />
          </label>
          <label>
            <span>{{ words.WebWeatherSky }}</span>
            <input v-model="weather.sky" maxlength="96" placeholder="current.code" />
          </label>
        </div>
        <div class="pair equal">
          <label>
            <span>US AQI</span>
            <input v-model="weather.aqi" maxlength="96" placeholder="current.aqi" />
          </label>
          <label>
            <span>UV</span>
            <input v-model="weather.uv" maxlength="96" placeholder="current.uv" />
          </label>
        </div>
        <label>
          <span>{{ words.LocationQuery }}</span>
          <input v-model="weather.name" maxlength="96" placeholder="city" />
        </label>
        <p class="hint">{{ words.WebWeatherName }}</p>
      </div>
      <p class="hint" v-show="weatherCurrentOnly">{{ words.WeatherCurrentOnly }}</p>
    </fieldset>
    <div class="actions">
      <button type="button" @click="resetWeather" :disabled="busy">{{ words.Cancel }}</button>
      <button type="submit" class="primary" :disabled="busy" :aria-busy="operation === 'weather'">
        {{ words.WebWeatherApply }}
      </button>
    </div>
  </form>
</template>

<style scoped>
output {
  text-align: right;
}
/* The custom source fields share the fieldset grid and its gaps. */
.fields {
  display: contents;
}
@media (max-width: 820px) {
  form > h2 {
    display: none;
  }
}
</style>
