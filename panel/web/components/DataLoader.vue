<script setup lang="ts">
import { useStation } from '../station';

defineProps<{ label?: string; compact?: boolean }>();
const { words } = useStation();
</script>

<template>
  <span class="loader" :class="{ compact }" role="status">
    <span class="loader-label">{{ label ?? words.WebLoading }}</span>
  </span>
</template>
