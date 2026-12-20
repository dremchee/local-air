<script setup lang="ts">
import { LogOut } from '@lucide/vue';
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
const activeIcon = computed(() => links.value.find((item) => item.id === tab.value)?.icon);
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
            <LogOut class="icon" aria-hidden="true" />
            <span>{{ words.WebSignOut }}</span>
          </button>
        </header>
        <div class="layout">
          <nav :aria-label="words.Settings">
            <component :is="activeIcon" class="icon active-icon" aria-hidden="true" />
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
              <component :is="item.icon" class="icon" aria-hidden="true" />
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
  border-bottom: 1px solid var(--row);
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
  color: var(--ink);
  background: var(--row);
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
  background: var(--field);
}
nav button[aria-current] {
  background: var(--accent);
  color: var(--on-accent);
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
.active-icon,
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
    position: relative;
    top: auto;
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
  .active-icon {
    display: block;
    position: absolute;
    top: 50%;
    left: 14px;
    transform: translateY(-50%);
    pointer-events: none;
  }
  nav select {
    display: block;
    padding-left: 48px;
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
