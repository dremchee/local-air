<script setup lang="ts">
import { computed, onActivated, onDeactivated, onMounted, onUnmounted, shallowRef } from 'vue';

import { downloadJournal, request } from '../api';
import { useStation } from '../station';
import type { Maintenance, OnlineStatus, OtaStatus, Sample } from '../types';
import FirmwareUpdate from './FirmwareUpdate.vue';
import MaintenanceBackup from './MaintenanceBackup.vue';

const {
  words,
  busy,
  operation,
  info,
  ask,
  toggleDiagnostics,
  metric,
  sensor,
  failure,
  language,
  preview,
  perform,
} = useStation();
const maintenance = shallowRef<Maintenance | null>(null);
const unavailable = shallowRef(false);
const loading = shallowRef(false);
let active = false;
let timer: ReturnType<typeof setTimeout> | undefined;
let refreshPending = false;

function schedule() {
  clearTimeout(timer);
  if (active && !document.hidden) timer = setTimeout(refresh, 5000);
}
async function refresh() {
  if (!active || document.hidden) return;
  if (loading.value) {
    refreshPending = true;
    return;
  }
  if (busy.value) {
    clearTimeout(timer);
    timer = setTimeout(refresh, 250);
    return;
  }
  loading.value = true;
  clearTimeout(timer);
  try {
    const next = await request('maintenance');
    if (active) {
      maintenance.value = next;
      unavailable.value = false;
    }
  } catch (error) {
    if (!active) return;
    if (error === 401) failure(error);
    else unavailable.value = true;
  } finally {
    loading.value = false;
    if (refreshPending) {
      refreshPending = false;
      refresh();
    } else schedule();
  }
}
function start() {
  if (active) return;
  active = true;
  refresh();
  document.addEventListener('visibilitychange', refresh);
}
function stop() {
  active = false;
  clearTimeout(timer);
  document.removeEventListener('visibilitychange', refresh);
}
onMounted(start);
onActivated(start);
onDeactivated(stop);
onUnmounted(stop);

function acceptOta(ota: OtaStatus) {
  if (maintenance.value) maintenance.value = { ...maintenance.value, ota };
}
function acceptOnline(online: OnlineStatus) {
  if (maintenance.value) maintenance.value = { ...maintenance.value, online };
}
const number = (value: number | null) =>
  value == null ? '—' : new Intl.NumberFormat(language.value.locale).format(value);
const size = (value: number | null) =>
  value == null
    ? '—'
    : new Intl.NumberFormat(language.value.locale, { maximumFractionDigits: 1 }).format(value / 1024) +
      ' MiB';
const uptime = (value: number | null) => {
  if (value == null) return '—';
  const hours = Math.floor(value / 3600);
  const minutes = Math.floor((value % 3600) / 60);
  return `${number(hours)}h ${number(minutes)}m`;
};
const diagnosticRows = computed(() => {
  const diag = maintenance.value?.diagnostics;
  if (!diag) return [];
  return [
    [words.value.WebUptime, uptime(diag.uptimeSeconds)],
    [words.value.WebFreeStorage, size(diag.freeKiB)],
    [words.value.WebMemory, size(diag.memoryKiB)],
    [words.value.WebBattery, diag.batteryPercent == null ? '—' : number(diag.batteryPercent) + '%'],
    [
      words.value.WebCharge,
      diag.charging == null ? '—' : diag.charging ? words.value.WebCharging : words.value.WebNotCharging,
    ],
    [words.value.WebRenderer, diag.renderer || '—'],
    [words.value.WebCycles, number(diag.cycles)],
    ...(diag.journalKiB == null ? [] : [[words.value.DebugJournal, number(diag.journalKiB) + ' KiB']]),
  ];
});
const journal = () => perform('journal-download', downloadJournal);
function sampleLine(s: Sample, i: number) {
  const reading = s.raw == null ? '—' : s.raw + ' ' + (sensor(i)?.unit ?? '');
  return [
    words.value.DiagnosticRaw + ' ' + reading,
    words.value.DiagnosticAge + ' ' + (s.age == null ? '—' : s.age + ' ' + words.value.DiagnosticMs),
    words.value.DiagnosticPolls + ' ' + (s.polls ?? '—'),
    words.value.DiagnosticErrors + ' ' + (s.failures ?? '—'),
  ].join(' · ');
}
const confirmReset = () => ask('reset');
</script>
<template>
  <section id="system">
    <FirmwareUpdate
      :ota="maintenance?.ota ?? null"
      :on-battery="maintenance?.updatesOnBattery ?? false"
      :online="maintenance?.online ?? null"
      :unavailable="unavailable"
      @refresh="refresh"
      @status="acceptOta"
      @online="acceptOnline"
    />
    <div v-if="unavailable && !preview" class="maintenance-status">
      <p role="status">{{ words.WebMaintenanceUnavailable }}</p>
      <button class="subtle" type="button" :disabled="loading || busy" @click="refresh">
        {{ words.Retry }}
      </button>
    </div>
    <h2>{{ words.About }}</h2>
    <fieldset>
      <template v-for="item in info.about" :key="item[0]">
        <div class="datum">
          <span>{{ item[0] }}</span>
          <strong>{{ item[1] }}</strong>
        </div>
      </template>
    </fieldset>
    <p v-if="maintenance?.diagnostics.displayHeld" class="error" role="alert">
      {{ words.WebDisplayHeld }}
    </p>
    <details @toggle="toggleDiagnostics">
      <summary>{{ words.Diagnostics }}</summary>
      <div v-for="item in diagnosticRows" :key="item[0]" class="datum diagnostic">
        <span>{{ item[0] }}</span>
        <strong>{{ item[1] }}</strong>
      </div>
      <button
        v-if="maintenance?.diagnostics.journalKiB"
        type="button"
        class="subtle"
        :disabled="busy"
        :aria-busy="operation === 'journal-download'"
        @click="journal"
      >
        {{ words.WebJournalDownload }}
      </button>
      <template v-for="(sample, index) in info.samples" :key="index">
        <div class="sample">
          <strong>{{ metric(index) }}</strong>
          <p>{{ sampleLine(sample, index) }}</p>
        </div>
      </template>
    </details>
    <MaintenanceBackup
      :available="maintenance?.backup ?? false"
      :update-pending="['pending', 'trial'].includes(maintenance?.ota.state ?? '')"
      @refresh="refresh"
    />
    <details>
      <summary>{{ words.ResetSettings }}</summary>
      <p>{{ words.ResetScope }}</p>
      <p>{{ words.ResetPreserved }}</p>
      <button
        type="button"
        class="danger"
        @click="confirmReset"
        :aria-busy="operation === 'reset'"
        :disabled="busy"
      >
        {{ words.ResetSettings }}
      </button>
    </details>
  </section>
</template>

<style scoped>
.datum {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  text-align: left;
  overflow-wrap: anywhere;
}
.datum span {
  color: var(--soft);
}
.datum strong {
  font-weight: 500;
  text-align: right;
}
.diagnostic {
  padding-block: 9px;
  border-bottom: 1px solid var(--border);
}
.maintenance-status {
  display: flex;
  align-items: center;
  gap: 12px;
  margin-bottom: 24px;
  color: var(--soft);
}
.sample {
  font-size: 0.94rem;
  color: var(--soft);
  margin-top: 12px;
  overflow-wrap: anywhere;
}
.sample strong {
  color: var(--ink);
}
.sample p {
  margin-top: 4px;
}
</style>
