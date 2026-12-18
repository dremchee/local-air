<script setup lang="ts">
import { computed, shallowRef, watch } from 'vue';
import { RouterView, useRouter } from 'vue-router';

import ConfirmDialog from './components/ConfirmDialog.vue';
import LoginView from './components/LoginView.vue';
import ToastStack from './components/ToastStack.vue';
import { pages } from './router';
import { provideStation } from './station';
import type { Language } from './types';

const props = defineProps<{ language: Language }>();
const { words, restoring, preview, session, revision, operation, busy, tab, logout, confirmation } =
  provideStation(props.language);
const router = useRouter();
const links = computed(() =>
  pages.map(({ name, icon, label }) => ({ id: name, icon, label: words.value[label] ?? label })),
);
const backwards = shallowRef(false);
watch(tab, (next, previous) => {
  const index = (name: string) => pages.findIndex((page) => page.name === name);
  backwards.value = index(next) < index(previous);
});
function selectTab(name: string) {
  if (!busy.value) void router.push({ name });
}
function changeTab(event: Event) {
  selectTab((event.target as HTMLSelectElement).value);
}
</script>
<template>
  <div v-if="restoring" id="startup" role="status">{{ words.MqttChecking }}</div>
  <template v-else>
    <svg class="symbols" xmlns="http://www.w3.org/2000/svg" aria-hidden="true">
      <defs>
        <symbol id="icon-air" viewBox="0 0 88 88" stroke-width="5.5">
          <path d="M15 30h19a10 10 0 1 0-10-12M7 44h59a12 12 0 1 0-12-14M19 58h31a10 10 0 1 1-10 12" />
        </symbol>
        <symbol id="cloud" viewBox="0 0 24 24">
          <path
            d="M7 18H6a4.5 4.5 0 0 1-.7-8.94 7 7 0 0 1 13.45.12A4.5 4.5 0 0 1 18 18h-1M12 12v9m-3-6 3-3 3 3"
          />
        </symbol>
        <symbol id="screen" viewBox="0 0 24 24">
          <rect x="3" y="3" width="18" height="18" rx="4" />
          <circle cx="12" cy="12" r="3" />
          <path d="M12 6v1m0 10v1m-6-6h1m10 0h1" />
        </symbol>
        <symbol id="guard" viewBox="0 0 24 24">
          <path d="m12 2 8 3v6q0 7-8 11-8-4-8-11V5Z" />
          <path d="m8.8 12 2 2 4.5-4.5" />
        </symbol>
        <symbol id="eye" viewBox="0 0 24 24">
          <path d="M2 12q10-15 20 0-10 15-20 0Z" />
          <circle cx="12" cy="12" r="3.3" />
        </symbol>
        <symbol id="eye-off" viewBox="0 0 24 24">
          <path
            d="M3 3l18 18M9.5 5Q15.75 2.625 22 12q-1.2 1.8-2.4 3.17M17.35 17.35Q9.675 23.5 2 12q2.325-3.49 4.65-5.35"
          />
          <path d="M9.67 9.67a3.3 3.3 0 0 0 4.66 4.66" />
        </symbol>
        <symbol id="exit" viewBox="0 0 24 24">
          <path d="M10 4H5q-2 0-2 2v12q0 2 2 2h5m5-13 5 5-5 5m5-5H8" />
        </symbol>
        <symbol id="icon-sensors" viewBox="0 0 24 24"><path d="M3 12h4l3-8 4 16 3-8h4" /></symbol>
        <symbol id="icon-regional" viewBox="0 0 24 24">
          <path d="M12 2a10 10 0 1 0 0 20 10 10 0 1 0 0-20M2 12h20M12 2q-9 10 0 20 9-10 0-20" />
        </symbol>
        <symbol id="icon-location" viewBox="0 0 24 24">
          <path d="M12 22s7-6.2 7-12a7 7 0 0 0-14 0c0 5.8 7 12 7 12Z" />
          <circle cx="12" cy="10" r="2.5" />
        </symbol>
        <symbol id="icon-system" viewBox="0 0 24 24">
          <path d="M3 5h18v13H3zM8 22h8m-4-4v4M7 9h3m-3 5h7" />
        </symbol>
        <symbol id="icon-wifi" viewBox="0 0 24 24">
          <path d="M2 8q10-9 20 0M5 12q7-6 14 0m-11 4q4-3 8 0m-4 4v.1" />
        </symbol>
      </defs>
    </svg>
    <div id="demo" v-show="preview">{{ words.WebPreview }}</div>
    <main>
      <LoginView v-if="!session" />
      <section id="settings" v-else :key="revision">
        <header>
          <h1 class="brand">
            Local Air
            <span>· CGS1</span>
            <button
              type="button"
              class="version"
              :title="words.SystemUpdate"
              :aria-label="words.SystemUpdate + ' · Local Air v' + session.info.panelVersion"
              :disabled="busy"
              @click="selectTab('system')"
            >
              v{{ session.info.panelVersion }}
            </button>
          </h1>
          <button
            type="button"
            id="logout"
            :aria-busy="operation === 'logout'"
            @click="logout"
            :disabled="busy"
            :aria-label="words.WebSignOut"
          >
            <svg class="icon" aria-hidden="true"><use href="#exit" /></svg>
            <span>{{ words.WebSignOut }}</span>
          </button>
        </header>
        <div class="layout">
          <nav :aria-label="words.Settings">
            <select :aria-label="words.Settings" :value="tab" @change="changeTab" :disabled="busy">
              <option v-for="item in links" :key="item.id" :value="item.id">{{ item.label }}</option>
            </select>
            <button
              type="button"
              v-for="item in links"
              :key="item.id"
              :data-tab="item.id"
              @click="selectTab(item.id)"
              :aria-current="tab === item.id ? 'page' : undefined"
              :disabled="busy"
            >
              <svg class="icon" aria-hidden="true"><use :href="'#' + item.icon" /></svg>
              <span>{{ item.label }}</span>
            </button>
          </nav>
          <div class="work" :class="{ backwards }">
            <RouterView v-slot="{ Component }">
              <KeepAlive
                include="DisplayView,SensorsView,RegionalView,LocationView,MqttView,WifiView,SystemView"
                :max="7"
              >
                <component :is="Component" />
              </KeepAlive>
            </RouterView>
          </div>
        </div>
        <ToastStack />
      </section>
    </main>
    <ConfirmDialog v-if="confirmation" :dialog="confirmation" @close="confirmation = undefined" />
  </template>
</template>

<style scoped>
.symbols {
  position: absolute;
  width: 0;
  height: 0;
  overflow: hidden;
}
#demo {
  padding: 9px;
  font-size: 0.81rem;
  text-align: center;
  color: var(--amber);
}
main {
  max-width: 1000px;
  margin: auto;
}
header,
#logout {
  display: flex;
  align-items: center;
}
header {
  padding: 16px 0;
  border-bottom: 1px solid #2a2e47;
  gap: 28px;
}
.brand {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  font-size: 1.25rem;
  font-weight: 600;
  letter-spacing: -0.02em;
}
:where(.brand) span {
  margin-left: 6px;
  color: var(--soft);
  font-size: 0.8em;
  font-weight: 450;
}
.version {
  margin-left: 10px;
  font-size: 0.8rem;
  font-weight: 500;
  color: #bfcbff;
  background: #222b50;
  padding: 0 9px;
  min-height: 28px;
  letter-spacing: 0.01em;
}
#logout {
  margin-left: auto;
  padding: 0 14px;
  background: transparent;
  color: var(--soft);
}
.layout {
  display: grid;
  grid-template-columns: 230px minmax(0, 1fr);
  gap: clamp(32px, 6vw, 84px);
  padding-top: 36px;
}
nav {
  display: flex;
  flex-direction: column;
  gap: 8px;
  align-self: start;
  position: sticky;
  top: 24px;
}
nav button {
  font-size: 1.07rem;
  justify-content: start;
  text-align: left;
  gap: 12px;
  min-height: 50px;
  background: transparent;
  color: var(--soft);
}
nav button:disabled {
  opacity: 1;
}
nav button:hover {
  background: #1b1e33;
}
nav button[aria-current] {
  background: #293567;
  color: white;
}
nav button span {
  min-width: 0;
  overflow-wrap: anywhere;
}
.work {
  min-width: 0;
  /* Leave room below the last action row for a one-line confirmation. */
  padding-bottom: 66px;
}
.backwards {
  --page-offset: -10px;
}
@media (prefers-reduced-motion: no-preference) {
  /* Cached views are reinserted on navigation. Multi-form views animate as one. */
  .work > :deep(:is(form, section)) {
    animation: page-in 220ms var(--ease-out);
  }
  @keyframes page-in {
    from {
      opacity: 0;
      transform: translateY(var(--page-offset, 10px));
    }
  }
}
nav select {
  display: none;
  margin: 0;
}
@media (max-height: 565px) {
  nav {
    position: static;
  }
}
@media (max-width: 820px) {
  .layout {
    display: block;
    padding-top: 20px;
  }
  nav {
    position: static;
    flex-direction: row;
    margin-bottom: 20px;
    gap: 6px;
  }
  header {
    padding: 16px 0;
    gap: 12px;
  }
  nav button {
    display: none;
  }
  nav select {
    display: block;
    background-color: var(--row);
    font-weight: 550;
  }
}
@media (max-width: 550px) {
  .brand {
    font-size: 1.05rem;
  }
  #logout {
    padding: 0 8px;
    min-width: 40px;
  }
  #logout span {
    display: none;
  }
}
</style>
