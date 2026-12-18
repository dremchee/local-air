<script setup lang="ts">
import { shallowRef, useTemplateRef } from 'vue';

import { downloadBackup, restoreBackup } from '../api';
import { useStation } from '../station';

const props = defineProps<{ available: boolean; updatePending: boolean }>();
const emit = defineEmits<{ refresh: [] }>();
const { words, busy, operation, perform, load, toast, failure } = useStation();
const picker = useTemplateRef<HTMLInputElement>('picker');
const file = shallowRef<File>();

function choose(event: Event) {
  const input = event.target as HTMLInputElement;
  const selected = input.files?.[0];
  file.value = undefined;
  if (!selected) return;
  if (!selected.name.toLowerCase().endsWith('.json') || selected.size === 0 || selected.size > 512 * 1024) {
    input.value = '';
    toast.error('WebCheckFields');
    return;
  }
  file.value = selected;
}
function download() {
  if (!props.available) return;
  return perform('backup-download', downloadBackup);
}
function restore() {
  const selected = file.value;
  if (!selected || !props.available || props.updatePending) return;
  return perform(
    'backup-restore',
    async () => {
      let partial = false;
      try {
        await restoreBackup(selected, () => {});
      } catch (error) {
        // History may have merged before the settings write failed.
        // Reload the actual committed values, without resubmitting the backup.
        if (error !== 409) throw error;
        partial = true;
      }
      file.value = undefined;
      if (picker.value) picker.value.value = '';
      await load();
      if (partial) toast.warning('WebBackupPartial');
      else toast.success('WebBackupRestored');
      emit('refresh');
    },
    (error) => {
      if (error === 403) toast.warning('WebBackupRejected');
      else failure(error);
      emit('refresh');
    },
  );
}
</script>

<template>
  <details>
    <summary>{{ words.WebBackup }}</summary>
    <p>{{ words.WebBackupScope }}</p>
    <template v-if="available">
      <div class="backup-controls">
        <button type="button" :disabled="busy" :aria-busy="operation === 'backup-download'" @click="download">
          {{ words.WebBackupDownload }}
        </button>
        <div class="restore">
          <label for="backup-file">{{ words.WebBackupFile }}</label>
          <input
            ref="picker"
            id="backup-file"
            type="file"
            accept=".json,application/json"
            :disabled="busy"
            @change="choose"
          />
          <p>{{ words.WebBackupReview }}</p>
          <button
            type="button"
            class="primary"
            :disabled="busy || !file || updatePending"
            :aria-busy="operation === 'backup-restore'"
            @click="restore"
          >
            {{ words.WebBackupRestore }}
          </button>
        </div>
      </div>
    </template>
    <p v-else>{{ words.WebMaintenanceUnavailable }}</p>
  </details>
</template>

<style scoped>
.backup-controls,
.restore {
  display: grid;
  justify-items: start;
  gap: 12px;
  margin-top: 16px;
}
.restore {
  width: 100%;
  border-top: 1px solid var(--border);
  padding-top: 16px;
  margin-top: 0;
}
.restore input {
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
.restore p {
  margin: 0;
}
</style>
