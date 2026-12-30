<script setup lang="ts">
import { ArrowUpRight } from '@lucide/vue';
import { computed, onActivated, onDeactivated, onMounted, onUnmounted, shallowRef, watch } from 'vue';

import { downloadJournal, request } from '../api';
import { metrics } from '../metrics';
import { useStation } from '../station';
import type { Maintenance, OnlineStatus, OtaStatus } from '../types';
import DataLoader from './DataLoader.vue';
import FirmwareUpdate from './FirmwareUpdate.vue';
import MaintenanceBackup from './MaintenanceBackup.vue';
import SettingsLink from './SettingsLink.vue';
import SystemResources from './SystemResources.vue';

const { words, busy, operation, info, ask, metric, sensor, failure, language, preview, perform } =
  useStation();
const props = defineProps<{ group?: string }>();
const needsMaintenance = computed(() => props.group !== 'system/about');
const maintenance = shallowRef<Maintenance | null>(null);
const unavailable = shallowRef(false);
const loading = shallowRef(false);
let active = false;
let timer: ReturnType<typeof setTimeout> | undefined;
let refreshPending = false;

function schedule() {
  clearTimeout(timer);
  if (active && needsMaintenance.value && !document.hidden) timer = setTimeout(refresh, 5000);
}
async function refresh() {
  if (!active || !needsMaintenance.value || document.hidden) return;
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
watch(needsMaintenance, (needed) => {
  if (needed) refresh();
  else clearTimeout(timer);
});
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
const columns = computed(() => [
  words.value.DiagnosticRaw,
  words.value.DiagnosticAge,
  words.value.DiagnosticPolls,
  words.value.DiagnosticErrors,
]);
const samples = computed(() =>
  info.value.samples.map((s, i) => [
    s.raw == null ? '—' : s.raw + ' ' + (sensor(i)?.unit ?? ''),
    s.age == null ? '—' : s.age + ' ' + words.value.DiagnosticMs,
    s.polls ?? '—',
    s.failures ?? '—',
  ]),
);
const confirmReset = () => ask('reset');
</script>
<template>
  <section id="system" :key="group" class="page-enter">
    <template v-if="!group">
      <h2>{{ words.System }}</h2>
      <SettingsLink to="system/update" />
      <SettingsLink to="system/about" />
      <p v-if="maintenance?.diagnostics.displayHeld" class="error" role="alert">
        {{ words.WebDisplayHeld }}
      </p>
      <SettingsLink to="system/diagnostics" />
      <DataLoader v-if="!maintenance && !unavailable" />
      <MaintenanceBackup
        v-else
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
    </template>
    <template v-else-if="group === 'system/update'">
      <FirmwareUpdate
        :ota="maintenance?.ota ?? null"
        :on-battery="maintenance?.updatesOnBattery ?? false"
        :online="maintenance?.online ?? null"
        :unavailable="unavailable"
        @refresh="refresh"
        @status="acceptOta"
        @online="acceptOnline"
      />
    </template>
    <template v-else-if="group === 'system/about'">
      <h2>{{ words.About }}</h2>
      <fieldset>
        <template v-for="item in info.about" :key="item[0]">
          <div class="datum">
            <span>{{ item[0] }}</span>
            <a
              v-if="item[0] === words.FirmwareAuthor || item[0] === words.Repository"
              :href="(item[0] === words.Repository ? 'https://github.com/' : 'https://') + item[1]"
              target="_blank"
              rel="noopener noreferrer"
            >
              {{ item[1] }}
              <ArrowUpRight :size="17" aria-hidden="true" />
            </a>
            <strong v-else>{{ item[1] }}</strong>
          </div>
        </template>
      </fieldset>
    </template>
    <template v-else>
      <h2>{{ group === 'system/diagnostics' ? words.Diagnostics : words.Processes }}</h2>
      <SystemResources
        :processes="group === 'system/diagnostics/processes'"
        :fallback="maintenance?.diagnostics"
        :loading-summary="group === 'system/diagnostics' && !maintenance && !unavailable"
      />
      <template v-if="group === 'system/diagnostics'">
        <SettingsLink to="system/diagnostics/processes" />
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
        <table class="samples" v-if="samples.length">
          <thead>
            <tr>
              <th scope="col">{{ words.WebMetric }}</th>
              <th v-for="label in columns" :key="label" scope="col">{{ label }}</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="(row, i) in samples" :key="i">
              <th scope="row">
                <span>
                  <component :is="metrics[i].icon" :size="16" :color="metrics[i].color" aria-hidden="true" />
                  {{ metric(i) }}
                </span>
              </th>
              <td v-for="(value, j) in row" :key="j" :class="{ error: j === 3 && Number(value) > 0 }">
                <span>{{ columns[j] }}</span>
                {{ value }}
              </td>
            </tr>
          </tbody>
        </table>
      </template>
    </template>
    <div v-if="needsMaintenance && unavailable && !preview" class="maintenance-status">
      <p role="status">{{ words.WebMaintenanceUnavailable }}</p>
      <button class="subtle" type="button" :disabled="loading || busy" :aria-busy="loading" @click="refresh">
        {{ words.Retry }}
      </button>
    </div>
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
.datum a {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  color: var(--ink);
  text-underline-offset: 4px;
  text-decoration-color: #ffffff60;
  white-space: nowrap;
}
.datum a:hover {
  color: var(--green);
}
.datum strong {
  font-weight: 500;
  text-align: right;
}
.settings-link {
  margin-block: 16px;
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
.samples {
  width: 100%;
  margin-top: 16px;
  border-collapse: collapse;
  font-size: 14px;
  text-align: right;
  font-variant-numeric: tabular-nums;
}
.samples th,
.samples td {
  font-weight: 400;
  padding: 13px 0 13px 10px;
}
.samples th:first-child {
  padding-left: 0;
  text-align: left;
}
.samples thead,
.samples td span {
  color: var(--soft);
  font-size: 13px;
}
.samples thead th {
  vertical-align: bottom;
}
.samples tbody tr {
  border-top: 1px solid var(--border);
}
.samples th span {
  display: flex;
  align-items: center;
  gap: 8px;
}
.samples th svg {
  flex: none;
}
.samples td span {
  display: none;
}
#system {
  container-type: inline-size;
}
@container (max-width:590px) {
  .samples,
  .samples tbody {
    display: block;
  }
  .samples thead {
    display: none;
  }
  .samples tbody tr {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 10px;
    padding-block: 16px;
    text-align: left;
  }
  .samples tbody tr:last-child {
    padding-bottom: 0;
  }
  .samples tbody th {
    grid-column: 1/-1;
    font-size: 16px;
  }
  .samples th,
  .samples td {
    padding: 0;
    overflow-wrap: anywhere;
  }
  .samples td span {
    display: block;
    margin-bottom: 2px;
  }
}
</style>
