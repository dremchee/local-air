<script setup lang="ts">
import { ArrowDown, ArrowUp } from '@lucide/vue';
import { computed, onUnmounted, shallowRef, watch } from 'vue';

import { request } from '../api';
import { useStation } from '../station';
import type { Maintenance, Resources } from '../types';

const props = defineProps<{ processes: boolean; fallback?: Maintenance['diagnostics'] }>();
const { tab, words, language, failure, busy } = useStation();
const data = shallowRef<Resources>();
const failed = shallowRef(false);
const waiting = shallowRef(true);
const visible = shallowRef(!document.hidden);
const visibility = () => {
  visible.value = !document.hidden;
};
document.addEventListener('visibilitychange', visibility);
onUnmounted(() => document.removeEventListener('visibilitychange', visibility));

watch(
  [() => tab.value === 'system' && visible.value, () => props.processes],
  ([active, tasks], _, cleanup) => {
    let stopped = false;
    let timer: ReturnType<typeof setTimeout>;
    cleanup(() => {
      stopped = true;
      clearTimeout(timer);
    });
    if (!active) {
      data.value = undefined;
      waiting.value = true;
      return;
    }
    async function poll() {
      if (!busy.value) {
        try {
          const result = await request(tasks ? 'resources/processes' : 'resources');
          if (stopped) return;
          waiting.value = !data.value && result.history.every((v) => v == null);
          data.value = result;
          failed.value = false;
        } catch (e) {
          if (stopped) return;
          failed.value = true;
          if (e === 401) failure(e);
        }
      }
      if (!stopped) timer = setTimeout(poll, failed.value ? 5000 : 1000);
    }
    poll();
  },
  { immediate: true },
);
const percent = (n: number | null) => (n == null ? '—' : n + '%');
const number = computed(() => new Intl.NumberFormat(language.value.locale, { maximumFractionDigits: 1 }));
type Key = 'name' | 'cpu' | 'mib';
const key = shallowRef<Key>('cpu');
const descending = shallowRef(true);
const columns = computed(() => ({
  name: words.value.ProcessName,
  cpu: words.value.Cpu + ', %',
  mib: words.value.RamMib,
}));
function sort(column: Key) {
  descending.value = key.value === column ? !descending.value : column !== 'name';
  key.value = column;
}
const rows = computed(() =>
  data.value?.processes?.slice().sort((a, b) => {
    const x = a[key.value],
      y = b[key.value];
    if (x == null || y == null) return Number(x == null) - Number(y == null);
    const order = typeof x === 'string' ? x.localeCompare(String(y)) : x - Number(y);
    return descending.value ? -order : order;
  }),
);
</script>
<template>
  <div class="resources">
    <template v-if="failed">
      <p role="status">{{ words.WebMaintenanceUnavailable }}</p>
      <div v-if="fallback?.memoryKiB != null" class="line">
        {{ words.WebMemory }}
        <span>{{ number.format(fallback.memoryKiB / 1024) }} MiB</span>
      </div>
      <div v-if="fallback?.freeKiB != null" class="line">
        {{ words.WebFreeStorage }}
        <span>{{ number.format(fallback.freeKiB / 1024) }} MiB</span>
      </div>
    </template>
    <p v-else-if="!data" role="status">{{ words.WebLoading }}</p>
    <template v-else>
      <div class="line">
        <b>{{ words.CpuLoad }}</b>
        <strong>{{ percent(data.history.at(-1) ?? null) }}</strong>
      </div>
      <template v-if="!processes">
        <div v-if="waiting" class="waiting" role="status">{{ words.WebLoading }}</div>
        <div v-else class="bars" aria-hidden="true">
          <i
            v-for="(v, i) in data.history"
            :key="i"
            :style="{ height: v == null ? '0' : Math.max(v, 3) + '%' }"
          />
        </div>
        <div class="line times">
          <span>{{ words.MinuteAgo }}</span>
          {{ words.TempRhNow }}
        </div>
      </template>
      <div class="cores">
        <div v-for="(v, i) in data.cores" :key="i">
          {{ words.Cpu }} {{ i + 1 }}
          <div class="track"><i :style="{ width: (v ?? 0) + '%' }" /></div>
          {{ percent(v) }}
        </div>
      </div>
      <template v-if="!processes">
        <div v-for="(cap, i) in data.capacities" :key="i" class="capacity">
          <div class="line">
            <span>{{ i ? words.DataFree : cap?.available ? words.RamAvailable : words.RamFree }}</span>
            <span v-if="cap">
              {{ number.format(cap.free / 1024) }}
              <span>{{ words.MibTotal.replace('{n}', number.format(cap.total / 1024)) }}</span>
            </span>
            <span v-else>—</span>
          </div>
          <div class="track" v-if="cap">
            <i
              :style="{ width: (cap.free / cap.total) * 100 + '%', background: i ? '#ffc36a' : '#6adddf' }"
            />
          </div>
        </div>
      </template>
    </template>
    <template v-if="processes && data && !failed">
      <p v-if="!rows" role="status">{{ words.WebLoading }}</p>
      <p v-else-if="!rows.length">{{ words.NoData }}</p>
      <div class="scroll" v-else>
        <table>
          <thead>
            <tr>
              <th
                v-for="(label, k) in columns"
                :key="k"
                scope="col"
                :aria-sort="key === k ? (descending ? 'descending' : 'ascending') : 'none'"
              >
                <button type="button" @click="sort(k)">
                  <component
                    v-if="key === k"
                    :is="descending ? ArrowDown : ArrowUp"
                    :size="15"
                    aria-hidden="true"
                  />
                  {{ label }}
                </button>
              </th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="(row, i) in rows" :key="i">
              <td>{{ row.name }}</td>
              <td>{{ row.cpu == null ? '—' : number.format(row.cpu) }}</td>
              <td>{{ number.format(row.mib) }}</td>
            </tr>
          </tbody>
        </table>
      </div>
    </template>
  </div>
</template>
<style scoped>
.resources {
  margin: 24px 0 12px;
  font-variant-numeric: tabular-nums;
}
.line,
.cores > div {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}
strong {
  font-size: 26px;
  font-weight: 500;
  color: var(--green);
}
.waiting {
  display: grid;
  place-items: center;
  height: 92px;
  color: var(--soft);
  font-size: 14px;
}
.bars {
  height: 92px;
  display: grid;
  grid-template-columns: repeat(60, 1fr);
  align-items: end;
  gap: clamp(1px, 0.5cqw, 4px);
  background: linear-gradient(transparent 49%, var(--border) 49% 50%, transparent 50%);
}
i {
  border-radius: 8px;
  background: var(--green);
  display: block;
  height: 100%;
}
.times,
.capacity span span {
  color: var(--soft);
}
.times {
  font-size: 13px;
  margin-top: 8px;
}
.cores {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 14px 8%;
  font-size: 14px;
  margin: 22px 0;
}
.track {
  height: 7px;
  flex: 1;
  background: var(--border);
  border-radius: 7px;
}
.cores > div {
  display: grid;
  grid-template-columns: auto 1fr 4ch;
  text-align: right;
}
.capacity {
  margin-top: 16px;
}
.capacity .track {
  margin-top: 9px;
}
.capacity .line > span + span {
  text-align: right;
}
.scroll {
  margin-top: 12px;
}
table {
  width: 100%;
  border-spacing: 0;
  font-size: 16px;
  text-align: right;
}
td {
  padding: 9px 0;
  border-top: 1px solid var(--border);
  overflow-wrap: anywhere;
}
th {
  position: sticky;
  top: 0;
  background: var(--bg);
  padding: 0;
}
td:first-child,
th:first-child {
  text-align: left;
}
button {
  color: var(--soft);
  background: transparent;
  padding: 0;
  gap: 3px;
  margin: 0;
  font-size: 13px;
}
button svg {
  flex: none;
}
th:not([aria-sort='none']) button,
button:hover {
  color: var(--ink);
}
@container (max-width:420px) {
  .cores {
    gap: 12px;
  }
  .cores > div {
    font-size: 12px;
    gap: 4px;
  }
  .capacity {
    font-size: 14px;
  }
  table {
    table-layout: fixed;
  }
  th:first-child {
    width: 40%;
  }
  button {
    font-size: 12px;
  }
}
</style>
