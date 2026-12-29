<script setup lang="ts">
import { LogOut, ChevronRight } from '@lucide/vue';
import { useRouter } from 'vue-router';

import { sections } from '../sections';
import { useStation } from '../station';
defineProps<{ sidebar?: boolean }>();
const { words, tab, logout, busy, operation } = useStation();
const router = useRouter();
</script>
<template>
  <nav class="settings-menu" :class="{ sidebar }" :aria-label="words.Settings">
    <h2 v-if="!sidebar">{{ words.Settings }}</h2>
    <div class="categories">
      <button
        type="button"
        v-for="item in sections"
        :key="item.name"
        :data-tab="item.name"
        :disabled="busy"
        :aria-current="tab === item.name ? 'page' : undefined"
        @click="router.push({ name: item.name })"
      >
        <span class="symbol" :style="{ color: item.color }">
          <component :is="item.icon" aria-hidden="true" />
        </span>
        <span>
          {{ words[item.label] ?? item.label }}
          <small v-if="!sidebar">{{ words[item.hint] }}</small>
        </span>
        <ChevronRight v-if="!sidebar" class="arrow" aria-hidden="true" />
      </button>
    </div>
    <button type="button" id="logout" :aria-busy="operation === 'logout'" :disabled="busy" @click="logout">
      <LogOut :size="18" />
      {{ words.WebSignOut }}
    </button>
  </nav>
</template>
<style scoped>
.settings-menu {
  display: grid;
  grid-template-columns: 1fr auto;
  align-items: center;
  gap: 40px;
}
h2 {
  margin: 0;
}
#logout {
  grid-column: 2;
  grid-row: 1;
  background: var(--card);
}
.categories {
  grid-column: 1/-1;
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 18px;
}
.categories button {
  font-weight: 400;
  text-align: left;
  background: var(--card);
  border-radius: 22px;
  justify-content: start;
  padding: 25px;
  gap: 20px;
  font-size: 20px;
  overflow-wrap: anywhere;
}
.symbol {
  display: grid;
  place-items: center;
  flex: none;
  width: 52px;
  height: 52px;
  background: color-mix(in srgb, currentColor 10%, transparent);
  border-radius: 16px;
}
.arrow {
  margin-left: auto;
  color: var(--soft);
  flex: none;
  width: 20px;
}
small {
  display: block;
  color: var(--soft);
  margin-top: 7px;
  font-size: 15px;
}
.sidebar,
.sidebar .categories {
  display: flex;
  flex-direction: column;
  align-items: stretch;
  gap: 6px;
}
.sidebar button {
  gap: 14px;
  justify-content: start;
  background: transparent;
  padding: 12px 16px;
  font-size: 17px;
  border-radius: 14px;
}
.sidebar .symbol {
  width: 26px;
  height: 26px;
  background: none;
}
.sidebar button[aria-current],
.sidebar button:hover {
  background: var(--card);
}
.sidebar #logout {
  margin-top: 18px;
  background: transparent;
  color: var(--soft);
}
@media (max-width: 850px) {
  .sidebar {
    display: none;
  }
  .settings-menu:not(.sidebar) {
    gap: 22px;
    grid-template-columns: minmax(0, 1fr);
  }
  .categories {
    grid-template-columns: 1fr;
    gap: 10px;
  }
  .categories button {
    padding: 16px;
    border-radius: 18px;
    font-size: 17px;
    gap: 14px;
  }
  .symbol {
    width: 42px;
    height: 42px;
    border-radius: 12px;
  }
  small {
    font-size: 13px;
    margin-top: 3px;
  }
  #logout {
    grid-area: auto;
  }
}
</style>
