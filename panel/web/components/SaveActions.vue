<script setup lang="ts">
import { useStation } from '../station';

defineProps<{ dirty: boolean }>();
const emit = defineEmits<{ undo: [] }>();
const { words, busy, operation } = useStation();
</script>
<template>
  <div class="actions">
    <button type="button" class="undo" @click="emit('undo')" :disabled="!dirty || busy">
      {{ words.Cancel }}
    </button>
    <button type="submit" class="primary" :disabled="!dirty || busy" :aria-busy="operation === 'save'">
      {{ words.MqttApply }}
    </button>
  </div>
</template>
