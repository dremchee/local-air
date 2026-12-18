<script setup lang="ts">
import { computed, shallowRef, useTemplateRef } from 'vue';

import { request, uploadFirmware } from '../api';
import { useStation } from '../station';
import type { OtaStatus } from '../types';

const props = defineProps<{ ota: OtaStatus | null; unavailable: boolean }>();
const emit = defineEmits<{ refresh: []; status: [status: OtaStatus] }>();
const { words, info, busy, operation, run, perform, toast, failure } = useStation();
const selected = shallowRef<File>();
const picker = useTemplateRef<HTMLInputElement>('picker');
const progress = shallowRef(0);
const uploading = computed(() => operation.value === 'ota-upload');
const installing = computed(() => operation.value === 'ota-install');
const available = computed(() => props.ota?.enabled);
const canUpload = computed(
  () => available.value && !['pending', 'trial'].includes(props.ota?.state ?? 'disabled'),
);
const stateLabel = computed(() => {
  if (!props.ota && !props.unavailable) return 'MqttChecking';
  if (!available.value) return 'WebUpdateUnavailable';
  return (
    {
      disabled: 'WebUpdateUnavailable',
      idle: 'WebFirmwareIdle',
      ready: 'WebFirmwareReady',
      pending: 'WebFirmwarePending',
      trial: 'WebFirmwareTrial',
      installed: 'WebFirmwareInstalled',
      rollback: 'WebFirmwareRollback',
    }[props.ota!.state] ?? 'WebError'
  );
});

function choose(event: Event) {
  const input = event.target as HTMLInputElement;
  const file = input.files?.[0];
  selected.value = undefined;
  if (!file) return;
  if (!file.name.toLowerCase().endsWith('.laota') || file.size === 0 || file.size > 32 * 1024 * 1024 + 4172) {
    input.value = '';
    toast.error('WebCheckFields');
    return;
  }
  selected.value = file;
  progress.value = 0;
}
function upload() {
  const file = selected.value;
  if (!file || !canUpload.value) return;
  return perform('ota-upload', async () => {
    const status = await uploadFirmware(file, (sent, total) => {
      progress.value = Math.min(100, Math.round((100 * sent) / total));
    });
    selected.value = undefined;
    if (picker.value) picker.value.value = '';
    emit('status', status);
    emit('refresh');
  });
}
function install() {
  const ota = props.ota;
  if (!available.value || !ota || ota.state !== 'ready') return;
  return perform(
    'ota-install',
    async () => {
      await request('ota/install', { sequence: ota.sequence });
      emit('status', { ...ota, state: 'pending' });
      emit('refresh');
    },
    (error) => {
      if (error === 403) toast.warning('WebFirmwareRejected');
      else failure(error);
      emit('refresh');
    },
  );
}
</script>

<template>
  <section class="update" aria-labelledby="update-title">
    <h2 id="update-title">{{ words.SystemUpdate }}</h2>
    <div class="release">
      <div class="version">
        <svg class="icon" viewBox="0 0 24 24" aria-hidden="true">
          <path d="M12 16V4m-5 5 5-5 5 5M4 15v3a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-3" />
        </svg>
        <div>
          <strong>Local Air v{{ info.panelVersion }}</strong>
          <p>{{ info.trial ? words.TrialDisplay : words.BaseDisplay }}</p>
        </div>
      </div>
      <p v-if="info.versions" class="builds">
        <span>air-display {{ info.versions[1] }}</span>
        <span>local-air {{ info.versions[0] }}</span>
      </p>
      <p
        role="status"
        :class="{
          success: available && ['ready', 'installed'].includes(ota?.state ?? ''),
          warning: available && ota?.state === 'rollback',
        }"
      >
        {{ words[stateLabel] }}
      </p>
      <template v-if="available && ota">
        <div v-if="ota.version" class="candidate">
          <strong>{{ ota.version }}</strong>
          <p v-if="ota.notes" class="notes">{{ ota.notes }}</p>
        </div>
        <div v-if="canUpload" class="file-tools">
          <label class="file-label" for="firmware-file">{{ words.WebFirmwareFile }}</label>
          <input
            ref="picker"
            id="firmware-file"
            type="file"
            accept=".laota,application/octet-stream"
            :disabled="busy"
            @change="choose"
          />
          <button
            type="button"
            class="subtle"
            :aria-busy="uploading"
            :disabled="busy || !selected"
            @click="upload"
          >
            {{ words.WebFirmwareUpload }}
          </button>
          <div v-if="uploading" class="progress" role="status">
            <progress :value="progress" max="100" :aria-label="words.WebFirmwareProgress"></progress>
            <span>{{ progress }}%</span>
          </div>
        </div>
        <div v-if="ota.state === 'ready'" class="install">
          <p>{{ installing ? words.WebFirmwareReview : words.WebFirmwarePower }}</p>
          <button type="button" class="primary" :disabled="busy" :aria-busy="installing" @click="install">
            {{ words.WebFirmwareInstall }}
          </button>
        </div>
      </template>
      <div class="verify">
        <button
          v-if="info.canCheck || info.checking"
          class="subtle"
          type="button"
          :aria-busy="operation === 'verify' || info.checking"
          :disabled="busy || !info.canCheck"
          @click="run('verify', {})"
        >
          {{ words.CheckFiles }}
        </button>
        <p role="status" v-show="info.check !== words.CheckFiles">{{ info.check }}</p>
      </div>
    </div>
  </section>
</template>

<style scoped>
.update {
  margin-bottom: 28px;
}
.release {
  display: grid;
  gap: 16px;
  padding: clamp(16px, 3vw, 24px);
  border-radius: 20px;
  background: var(--row);
}
.version,
.verify,
.builds,
.progress {
  display: flex;
  align-items: center;
  gap: 10px 16px;
}
.version .icon {
  padding: 11px;
  width: 46px;
  height: 46px;
  background: #293567;
  color: #b6c7ff;
  border-radius: 14px;
}
strong {
  font-size: 1.15rem;
  font-weight: 570;
}
.version p,
.builds,
.verify,
.notes,
.file-label {
  color: var(--soft);
  font-size: 0.94rem;
}
.builds,
.verify {
  flex-wrap: wrap;
}
.verify,
.file-tools,
.install {
  border-top: 1px solid var(--border);
  padding-top: 15px;
}
.candidate {
  display: grid;
  gap: 8px;
  padding: 16px;
  border-radius: 12px;
  background: var(--field);
}
.notes {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}
.file-tools,
.install {
  display: grid;
  gap: 10px;
  justify-items: start;
}
.file-tools input {
  width: 100%;
  max-width: 100%;
  height: auto;
  padding: 8px;
}
input::file-selector-button {
  color: var(--ink);
  background: var(--row);
  border: 0;
  padding: 9px 12px;
  border-radius: 8px;
  margin-inline-end: 8px;
  font: inherit;
  cursor: pointer;
}
.progress {
  width: 100%;
  font-variant-numeric: tabular-nums;
}
.progress progress {
  flex: 1;
  min-width: 0;
  accent-color: var(--accent);
}
.success {
  color: var(--green);
}
.warning {
  color: var(--amber);
}
</style>
