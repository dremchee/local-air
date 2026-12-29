<script setup lang="ts">
import { ChevronRight } from '@lucide/vue';
import { useRouter } from 'vue-router';

import { groups } from '../groups';
import { useStation } from '../station';

defineProps<{ to: keyof typeof groups | 'screen'; dirty?: boolean }>();
const { words, busy } = useStation();
const router = useRouter();
</script>
<template>
  <button type="button" class="settings-link" :disabled="busy" @click="router.push({ name: to })">
    {{ to === 'screen' ? words.WebSavers : words[groups[to]] }}
    <span v-if="dirty" class="pending"></span>
    <ChevronRight :size="18" aria-hidden="true" />
  </button>
</template>
<style scoped>
.settings-link {
  display: flex;
  width: 100%;
  margin-top: 12px;
  padding: 17px 18px;
  gap: 12px;
  background: var(--card);
  text-align: left;
  justify-content: flex-start;
}
.settings-link:hover {
  background: var(--row);
}
.pending {
  width: 7px;
  height: 7px;
  background: var(--amber);
  border-radius: 50%;
}
svg {
  flex: none;
  margin-left: auto;
  color: var(--soft);
}
</style>
