<script setup lang="ts">
import { computed } from 'vue';

import { useStation } from '../station';
import type { Confirmation } from '../station';
import ModalDialog from './ModalDialog.vue';

const { dialog } = defineProps<{ dialog: Confirmation }>();
const emit = defineEmits<{ close: [] }>();
const { words, busy } = useStation();
const actionTitle = computed(
  () =>
    ({
      reload: words.value.WebReload,
      stop: words.value.WebStop,
      reset: words.value.ResetQuestion,
      forget: words.value.ForgetNetworkQuestion,
      join: dialog.ssid,
    })[dialog.kind],
);
const actionHint = computed(
  () =>
    ({
      reload: words.value.WebReloadHint,
      stop: words.value.WebStopHint,
      reset: words.value.ResetScope + ' ' + words.value.ResetPreserved,
      forget: words.value.WifiSwitchHint,
      join: words.value.WifiSwitchHint,
    })[dialog.kind],
);
const actionLabel = computed(
  () =>
    ({
      reload: words.value.WebReload,
      stop: words.value.WebStop,
      reset: words.value.Reset,
      forget: words.value.Forget,
      join: words.value.Join,
    })[dialog.kind],
);
function perform() {
  emit('close');
  dialog.confirm();
}
</script>
<template>
  <ModalDialog aria-labelledby="action-title" @close="emit('close')">
    <h3 id="action-title">{{ actionTitle }}</h3>
    <p>{{ actionHint }}</p>
    <form method="dialog" class="actions">
      <button type="submit">{{ words.Cancel }}</button>
      <button
        type="button"
        :class="['reset', 'forget', 'stop'].includes(dialog.kind) ? 'danger' : 'primary'"
        @click="perform"
        :disabled="busy"
      >
        {{ actionLabel }}
      </button>
    </form>
  </ModalDialog>
</template>
