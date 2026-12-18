<script setup lang="ts">
import { useStation } from '../station';
import type { Sample } from '../types';
import FirmwareUpdate from './FirmwareUpdate.vue';

const { words, busy, operation, info, ask, toggleDiagnostics, metric, unit } = useStation();
function sampleLine(s: Sample, i: number) {
  const reading = s.raw == null ? '—' : s.raw + ' ' + (i === 3 ? '%' : unit(i));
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
    <FirmwareUpdate />
    <h2>{{ words.About }}</h2>
    <fieldset>
      <template v-for="item in info.about" :key="item[0]">
        <div class="datum">
          <span>{{ item[0] }}</span>
          <strong>{{ item[1] }}</strong>
        </div>
      </template>
    </fieldset>
    <details @toggle="toggleDiagnostics">
      <summary>{{ words.Diagnostics }}</summary>
      <template v-for="(sample, index) in info.samples" :key="index">
        <div class="sample">
          <strong>{{ metric(index) }}</strong>
          <p>{{ sampleLine(sample, index) }}</p>
        </div>
      </template>
    </details>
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
