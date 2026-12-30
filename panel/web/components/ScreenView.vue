<script setup lang="ts">
import {
  ArrowLeft,
  Sun,
  Moon,
  Check,
  ChevronRight,
  Maximize,
  MonitorPlay,
  SlidersHorizontal,
} from '@lucide/vue';
import { computed, ref, watch, onDeactivated } from 'vue';
import { useRouter } from 'vue-router';

import { changed, copy } from '../api';
import { metrics } from '../metrics';
import { usePreviewClock } from '../previewClock';
import { useStation } from '../station';
import ClockFace from './ClockFace.vue';
import DataLoader from './DataLoader.vue';
import ModalDialog from './ModalDialog.vue';
import SaveActions from './SaveActions.vue';
import SaverSettings from './SaverSettings.vue';
const { saved, language, words, busy, operation, save, run, readings, feed, metric } = useStation();
const router = useRouter();
const faces = [3, 0, 1, 2];
const names = ['AnalogClock', 'FlipClock', 'FlipClockWithReadings', 'Eyes'];
function draft(profile = saved.value.display) {
  const { saver, saver_options, saver_min } = copy(profile);
  saver_options.grid ??= language.value.defaultGrid;
  saver_options.date ??= false;
  saver_options.full_clock_delay ??= language.value.defaultFullClock;
  return { saver, saver_options, saver_min };
}
const screen = ref(draft());
const detail = ref<number | null>(null);
const expanded = ref(false);
const night = ref(false);
const { now, tick } = usePreviewClock();
const started = ref(0);
watch([expanded, night], () => {
  if (!expanded.value) night.value = false;
  started.value = Date.now();
});
const elapsed = computed(() => Math.max(0, Math.floor((tick.value - started.value) / 1000)));
const previewKind = computed(() => detail.value ?? screen.value.saver);
const pending = computed(() => ({ ...screen.value, saver: previewKind.value }));
const dirty = computed(() => changed(pending.value, draft()));
let galleryDelay = screen.value.saver_min;
function leaveDetail() {
  screen.value = draft();
  screen.value.saver_min = galleryDelay;
  detail.value = null;
}
const name = computed(() => words.value[detail.value === null ? 'WebSavers' : names[detail.value]]);
function undo() {
  screen.value = draft();
  detail.value = null;
  expanded.value = false;
}
watch(
  () => saved.value.display,
  (next, previous) => {
    if (changed(draft(next), draft(previous))) undo();
  },
);
onDeactivated(() => {
  expanded.value = false;
});
function choose(kind: number) {
  galleryDelay = screen.value.saver_min;
  detail.value = kind;
  window.scrollTo(0, 0);
}
function submit() {
  if (!dirty.value || busy.value) return;
  const before = saved.value.display;
  return save('display', { before, after: { ...before, ...pending.value } });
}
</script>
<template>
  <form id="screen" @submit.prevent="submit">
    <div class="heading">
      <button
        v-if="detail !== null"
        class="gallery-back"
        type="button"
        :disabled="busy"
        :aria-label="words.Back"
        @click="leaveDetail"
      >
        <ArrowLeft :size="22" />
      </button>
      <h2>{{ name }}</h2>
      <button v-if="detail === null" type="button" :disabled="busy" @click="router.push('/display')">
        <SlidersHorizontal :size="18" />
        {{ words.WebDisplay }}
      </button>
      <button v-else type="button" :aria-label="words.Preview" @click="expanded = true">
        <Maximize :size="19" />
      </button>
    </div>
    <fieldset :disabled="busy" :class="{ editing: detail !== null }">
      <div v-if="detail === null" class="gallery" role="group" :aria-label="words.WebSavers">
        <button
          v-for="kind in faces"
          :key="kind"
          type="button"
          :data-face="kind"
          :aria-pressed="screen.saver === kind"
          @click="choose(kind)"
        >
          <ClockFace
            :now="now"
            :kind="kind"
            :options="screen.saver_options"
            :hidden="saved.display.hidden_cards"
          />
          <span>
            {{ words[names[kind]] }}
            <Check v-if="screen.saver === kind" class="check" :size="22" />
            <ChevronRight v-else :size="20" />
          </span>
        </button>
        <button
          v-if="saved.display.saver === null"
          type="button"
          :aria-pressed="screen.saver === null"
          @click="screen.saver = null"
        >
          {{ words.AddOns }}
          <Check v-if="screen.saver === null" />
        </button>
      </div>
      <button v-else class="enlarge" type="button" :aria-label="words.Preview" @click="expanded = true">
        <ClockFace
          :now="now"
          :kind="detail"
          :options="screen.saver_options"
          :hidden="saved.display.hidden_cards"
        />
      </button>
      <div class="options">
        <h3 v-if="detail !== null">
          {{ detail === 0 || detail === 2 ? words.WebOnDisplay : words.ScreenSaver }}
        </h3>
        <label class="choice">
          <span>{{ words.StartAfter }}</span>
          <select name="saver_min" v-model.number="screen.saver_min">
            <option v-for="delay in language.saverDelays" :key="delay" :value="delay">
              {{ delay === 99999 ? words.Never : delay + ' ' + words.MinuteShort }}
            </option>
          </select>
        </label>
        <SaverSettings
          v-if="detail !== null"
          v-model="screen.saver_options"
          :kind="detail"
          :hidden="saved.display.hidden_cards"
        />
        <div v-if="detail === null" class="preview">
          <button
            type="button"
            :disabled="dirty"
            :aria-busy="operation === 'preview'"
            @click="run('preview', {})"
          >
            <MonitorPlay :size="19" />
            {{ words.WebOnDevice }}
          </button>
          <button v-if="screen.saver !== null" type="button" @click="expanded = true">
            {{ words[names[screen.saver]] }}
            <Maximize :size="18" />
          </button>
        </div>
        <SaveActions v-if="detail !== null" :dirty="dirty" :label="words.WebApply" @undo="leaveDetail" />
        <SaveActions v-else-if="dirty" :dirty="dirty" @undo="undo" />
      </div>
    </fieldset>
    <DataLoader v-if="!feed" />
    <div class="strip" v-else-if="detail === 3 && readings.length">
      <div v-for="i in [2, 0, 1, 4, 3]" :key="i">
        <span>
          <component :is="metrics[i].icon" :size="18" :color="metrics[i].color" />
          {{ metric(i) }}
        </span>
        <strong>{{ readings[i].display ?? '—' }}</strong>
        {{ readings[i].unit }}
      </div>
    </div>
  </form>
  <ModalDialog
    v-if="expanded && previewKind !== null"
    class="expanded"
    :aria-label="words.Preview"
    @close="expanded = false"
  >
    <div class="segmented" role="group" :aria-label="words.Preview">
      <button type="button" :aria-pressed="!night" @click="night = false">
        <Sun :size="17" />
        {{ words.WebDay }}
      </button>
      <button type="button" :aria-pressed="night" @click="night = true">
        <Moon :size="17" />
        {{ words.AtNight }}
      </button>
    </div>
    <ClockFace
      :now="now"
      :night="night"
      :elapsed="elapsed"
      :kind="previewKind"
      :options="screen.saver_options"
      :hidden="saved.display.hidden_cards"
    />
  </ModalDialog>
</template>
<style scoped>
.heading {
  justify-content: start;
  gap: 17px;
  flex-wrap: nowrap;
}
.heading button {
  background: var(--card);
  flex: none;
}
.heading button:last-child {
  margin-left: auto;
}
.gallery-back {
  padding: 0;
  width: 46px;
  border-radius: 50%;
}
.gallery {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 24px;
  padding-bottom: 38px;
  border-bottom: 1px solid var(--border);
  margin-bottom: 6px;
}
.gallery button,
.enlarge {
  display: flex;
  align-items: stretch;
  flex-direction: column;
  justify-content: start;
  gap: 16px;
  background: none;
  padding: 0;
  text-align: left;
  font-size: 20px;
  font-weight: 400;
}
.gallery button span,
.preview {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  overflow-wrap: anywhere;
}
.gallery button span svg {
  color: var(--soft);
  flex: none;
}
.gallery button .check {
  background: var(--ink);
  color: var(--bg);
  border-radius: 50%;
  padding: 3px;
}
.gallery button[aria-pressed='true'] .face {
  border: 2px solid var(--ink);
}
.options {
  min-width: 0;
  display: grid;
  align-content: start;
  gap: 20px;
}
.options .actions {
  margin-top: 5px;
}
.options h3 {
  margin: 5px 0 8px;
  font-size: 23px;
}
.preview button {
  background: none;
  font-weight: 400;
  padding: 0;
  text-align: left;
}
.preview button:last-child {
  color: var(--soft);
}
.editing {
  grid-template-columns: 42% minmax(0, 1fr);
  gap: 5%;
  align-items: start;
}
.enlarge {
  cursor: zoom-in;
}
.expanded {
  width: 100%;
  max-width: none;
  height: 100dvh;
  max-height: 100dvh;
  border-radius: 0;
  background: #080909;
  padding: 0;
}
.expanded[open] {
  display: grid;
  place-items: center;
  grid-template-rows: 74px 1fr;
  padding-bottom: 14px;
}
.expanded .face {
  width: min(96vw, calc(100dvh - 88px));
}
.expanded .segmented {
  max-width: calc(100vw - 106px);
}
.expanded .segmented button {
  padding-inline: 10px;
  gap: 6px;
  min-width: 0;
  white-space: normal;
  font-size: 14px;
}
@media (max-width: 420px) {
  .expanded .segmented button {
    padding-inline: 6px;
    font-size: 13px;
  }
  .expanded .segmented svg {
    display: none;
  }
}
.strip {
  display: grid;
  grid-template-columns: repeat(5, minmax(0, 1fr));
  gap: 14px;
  margin-top: 32px;
}
.strip div {
  background: var(--card);
  padding: 16px;
  border-radius: 18px;
  color: var(--soft);
  font-size: 14px;
}
.strip span {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 10px;
  color: var(--ink);
}
.strip strong {
  font-size: 29px;
  font-weight: 400;
  color: var(--ink);
}
@media (max-width: 900px) {
  .gallery {
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 22px 14px;
    padding-bottom: 26px;
  }
  .gallery button {
    gap: 10px;
    font-size: 15px;
  }
  .editing {
    grid-template-columns: 1fr;
    gap: 18px;
  }
  .enlarge {
    width: min(100%, 400px);
    margin: auto;
  }
  .strip {
    grid-template-columns: 1fr 1fr;
  }
  .heading {
    gap: 9px;
  }
  .heading button {
    font-size: 13px;
    padding: 0 10px;
    min-height: 38px;
  }
  .gallery-back {
    width: 38px;
  }
  .options h3 {
    font-size: 19px;
  }
  .preview button:first-child {
    flex: none;
    max-width: 48%;
    overflow-wrap: normal;
  }
  .preview button:last-child {
    justify-content: flex-end;
    text-align: right;
  }
  .preview svg {
    flex: none;
  }
  .preview {
    font-size: 14px;
  }
}
@media (max-width: 480px) {
  .heading h2 {
    font-size: 20px;
  }
  .heading button:last-child {
    max-width: 48%;
    overflow-wrap: anywhere;
  }
  .strip div {
    padding: 12px;
  }
}
</style>
