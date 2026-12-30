<script setup lang="ts">
import { CircleArrowUp } from '@lucide/vue';
import { computed, shallowRef, useTemplateRef } from 'vue';

import { chooseUpload, request, uploadFirmware } from '../api';
import { useStation } from '../station';
import type { OnlineStatus, OtaStatus } from '../types';
import DataLoader from './DataLoader.vue';

const props = defineProps<{
  ota: OtaStatus | null;
  online: OnlineStatus | null;
  unavailable: boolean;
  onBattery: boolean;
}>();
const emit = defineEmits<{ refresh: []; status: [status: OtaStatus]; online: [status: OnlineStatus] }>();
const { words, info, busy, operation, run, perform, toast, failure, language } = useStation();
const selected = shallowRef<File>();
const picker = useTemplateRef<HTMLInputElement>('picker');
const progress = shallowRef(0);
const uploading = computed(() => operation.value === 'ota-upload');
const installing = computed(() => operation.value === 'ota-install');
const available = computed(() => props.ota?.enabled);
const running = computed(() => props.online?.checking || props.online?.downloading);
const offer = computed(() => {
  const update = props.online?.offer;
  if (!update || !props.ota || props.ota.sequence >= update.sequence) return null;
  return update;
});
const canUpload = computed(
  () => available.value && !['pending', 'trial'].includes(props.ota?.state ?? 'disabled'),
);
const stateLabel = computed(() => {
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

const onlineLabel = computed(() => {
  const online = props.online;
  if (!online) return '';
  if (online.checking) return 'OtaChecking';
  if (online.downloading) return 'OtaDownloading';
  if (online.result === 'available' && !offer.value) return '';
  return (
    {
      '': '',
      current: 'WebOnlineCurrent',
      available: 'OtaReady',
      staged: 'WebOnlineDownloaded',
      downloaded: 'WebOnlineDownloaded',
      busy: 'WebBusy',
      network: online.downloadFailed ? 'WebError' : 'WebOnlineFailed',
      invalid: 'WebOnlineInvalid',
      storage: 'WebOnlineStorage',
    } as const
  )[online.result];
});
const checkedAt = computed(() =>
  props.online?.checked
    ? new Date(props.online.checked * 1000).toLocaleString(language.value.locale, {
        dateStyle: 'short',
        timeStyle: 'short',
      })
    : '',
);
function setDaily(event: Event) {
  const input = event.target as HTMLInputElement;
  const enabled = input.checked;
  return perform('ota-online', async () => {
    try {
      emit('online', await request('ota/online', { enabled }));
    } catch (error) {
      input.checked = !enabled;
      throw error;
    }
  });
}
function checkNow() {
  const online = props.online;
  if (!online || running.value) return;
  return perform('ota-check', async () => {
    await request('ota/check', {});
    emit('online', { ...online, checking: true });
    emit('refresh');
  });
}
function download() {
  const online = props.online;
  const release = offer.value;
  if (!online || !release || running.value || !canUpload.value) return;
  return perform('ota-download', async () => {
    await request('ota/download', { sequence: release.sequence });
    emit('online', { ...online, downloading: true });
    emit('refresh');
  });
}
function choose(event: Event) {
  selected.value = chooseUpload(event, 'firmware', () => toast.error('WebCheckFields'));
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
        <CircleArrowUp class="icon" aria-hidden="true" />
        <div>
          <strong>Local Air v{{ info.panelVersion }}</strong>
          <p>{{ info.trial ? words.TrialDisplay : words.BaseDisplay }}</p>
        </div>
      </div>
      <p v-if="info.versions" class="builds">
        <span>air-display {{ info.versions[1] }}</span>
        <span>air-service {{ info.versions[0] }}</span>
      </p>
      <DataLoader v-if="!ota && !unavailable" />
      <p
        v-else-if="!offer || ota?.state !== 'idle'"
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
        <div v-if="online" class="online">
          <label class="toggle">
            <span>
              {{ words.WebOnlineDaily }}
              <DataLoader v-if="operation === 'ota-online'" compact />
            </span>
            <input
              type="checkbox"
              role="switch"
              :checked="online.enabled"
              :disabled="busy"
              @change="setDaily"
            />
          </label>
          <p class="hint">{{ words.WebOnlineHint }}</p>
          <div class="check">
            <button
              type="button"
              class="subtle"
              :aria-busy="online.checking || operation === 'ota-check'"
              :disabled="busy || running || !canUpload"
              @click="checkNow"
            >
              {{ words.WebOnlineCheck }}
            </button>
            <p v-if="onlineLabel" role="status">
              <template v-if="online.downloadFailed && !running">{{ words.OtaDownloadFailed }}.</template>
              {{ words[onlineLabel] }}
              <template v-if="checkedAt && !running">· {{ checkedAt }}</template>
            </p>
          </div>
          <div v-if="offer && canUpload && !online.checking" class="candidate">
            <strong>Local Air {{ offer.version }}</strong>
            <p v-if="offer.notes" class="notes">{{ offer.notes }}</p>
            <button
              type="button"
              class="primary"
              :disabled="busy || running"
              :aria-busy="online.downloading || operation === 'ota-download'"
              @click="download"
            >
              {{ words.OtaDownload }}
            </button>
          </div>
        </div>
        <div v-if="canUpload" class="file-tools">
          <label class="file-label" for="firmware-file">{{ words.WebFirmwareFile }}</label>
          <input
            ref="picker"
            id="firmware-file"
            type="file"
            accept=".lair,application/octet-stream"
            :disabled="busy"
            @change="choose"
          />
          <button
            type="button"
            class="subtle"
            :aria-busy="uploading"
            :disabled="busy || running || !selected"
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
          <p>
            {{
              installing
                ? words.WebFirmwareReview
                : onBattery
                  ? words.WebFirmwareBattery
                  : words.WebFirmwarePower
            }}
          </p>
          <button
            type="button"
            class="primary"
            :disabled="busy || running"
            :aria-busy="installing"
            @click="install"
          >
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
  background: var(--field);
  color: var(--ink);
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
.online,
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
.online,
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
.online .toggle {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 16px;
  width: 100%;
}
.hint,
.check p {
  color: var(--soft);
  font-size: 0.94rem;
}
.check {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 10px 16px;
}
.success {
  color: var(--green);
}
.warning {
  color: var(--amber);
}
</style>
