<script setup lang="ts">
import { ArrowLeft, Clock3 } from '@lucide/vue';
import { computed, onMounted, onUnmounted, ref } from 'vue';
import { RouterView, useRouter } from 'vue-router';

import { lastResponse, unreachable } from './api';
import ConfirmDialog from './components/ConfirmDialog.vue';
import LoginView from './components/LoginView.vue';
import SettingsView from './components/SettingsView.vue';
import ToastStack from './components/ToastStack.vue';
import { groups } from './groups';
import { mainPages } from './router';
import { sections } from './sections';
import { provideStation } from './station';
import type { Language } from './types';
const props = defineProps<{ language: Language }>();
const { words, restoring, preview, session, revision, busy, tab, page, confirmation, feed, language } =
  provideStation(props.language);
const router = useRouter();
const inner = computed(() => sections.some((p) => p.name === tab.value));
const parent = computed(() => page.value.split('/').slice(0, -1).join('/') || 'settings');
const parentLabel = computed(
  () =>
    groups[parent.value as keyof typeof groups] ??
    sections.find((s) => s.name === parent.value)?.label ??
    'Settings',
);
function goUp() {
  const target = { name: parent.value };
  if (window.history.state?.back === router.resolve(target).fullPath) router.back();
  else router.replace(target);
}
const icon = document.querySelector<HTMLLinkElement>('link[rel="icon"]')!.href;
const online = ref(navigator.onLine);
function network() {
  online.value = navigator.onLine;
}
onMounted(() => {
  window.addEventListener('offline', network);
  window.addEventListener('online', network);
});
onUnmounted(() => {
  window.removeEventListener('offline', network);
  window.removeEventListener('online', network);
});
const offline = computed(() => !online.value || unreachable.value || feed.value === 'offline');
const stamp = computed(() =>
  lastResponse.value?.toLocaleTimeString(language.value.locale, { hour: '2-digit', minute: '2-digit' }),
);
</script>
<template>
  <div v-if="restoring" id="startup" class="loader" role="status">{{ words.MqttChecking }}</div>
  <main v-else>
    <template v-if="!session">
      <p v-if="preview" class="demo">{{ words.WebPreview }}</p>
      <LoginView :icon="icon" />
    </template>
    <section id="settings" v-else :key="revision">
      <header>
        <h1>
          <img alt="" :src="icon" />
          Local Air
        </h1>
        <nav :aria-label="'Local Air'">
          <button
            v-for="p in mainPages"
            :key="p.name"
            :data-tab="p.name"
            :aria-current="(inner ? 'settings' : tab) === p.name ? 'page' : undefined"
            :disabled="busy"
            @click="router.push({ name: p.name })"
          >
            <component :is="p.icon" aria-hidden="true" :size="19" />
            {{ words[p.label] }}
          </button>
        </nav>
        <div class="status">
          <button
            class="version"
            :title="words.SystemUpdate"
            :disabled="busy"
            @click="router.push('/system/update')"
          >
            v{{ session.info.panelVersion }}
          </button>
          <span role="status" :class="{ offline }">{{ offline ? words.WebOffline : words.WebOnline }}</span>
        </div>
      </header>
      <div class="layout" :class="{ inner }">
        <SettingsView v-if="inner" sidebar />
        <div class="work">
          <button
            v-if="inner"
            type="button"
            class="back"
            :aria-label="words[parentLabel]"
            :disabled="busy"
            @click="goUp"
          >
            <ArrowLeft :size="22" />
          </button>
          <RouterView v-slot="{ Component }">
            <KeepAlive
              include="ScreenView,DisplayView,SensorsView,RegionalView,LocationView,MqttView,WifiView,SystemView"
              :max="8"
            >
              <component :is="Component" />
            </KeepAlive>
          </RouterView>
        </div>
      </div>
      <footer>
        <span v-if="stamp">
          <Clock3 :size="15" />
          {{ words.WebUpdated }} {{ stamp }}
        </span>
        <span v-if="preview" :title="words.WebPreview">{{ words.WebDemoValues }}</span>
      </footer>
      <ToastStack />
    </section>
    <ConfirmDialog v-if="confirmation" :dialog="confirmation" @close="confirmation = undefined" />
  </main>
</template>
<style scoped>
main {
  max-width: 1132px;
  margin: auto;
}
.demo {
  text-align: center;
  color: var(--soft);
  padding: 18px;
}
header {
  display: grid;
  grid-template-columns: 1fr auto 1fr;
  align-items: center;
  gap: 14px;
  padding: 28px 0 62px;
}
h1,
.status,
footer,
footer span,
.status span {
  display: flex;
  align-items: center;
  gap: 11px;
}
h1 {
  font-size: 24px;
  letter-spacing: -0.04em;
  font-weight: 600;
  white-space: nowrap;
}
img {
  width: 36px;
  color-scheme: dark;
}

header nav {
  display: flex;
  gap: 8px;
  background: var(--card);
  border-radius: 16px;
  padding: 4px;
}
header nav button,
.version {
  background: transparent;
  color: var(--soft);
  font-weight: 400;
  padding: 0 20px;
  min-height: 42px;
}
header nav button {
  flex: 1 0 auto;
  white-space: nowrap;
}
header nav button:hover,
.version:hover {
  color: var(--ink);
}
header nav button[aria-current] {
  background: var(--ink);
  color: var(--bg);
  border-radius: 12px;
}
.status {
  justify-content: end;
  font-size: 15px;
  white-space: nowrap;
}
.version {
  padding: 0 3px;
}
.status span::before {
  content: '';
  border-radius: 50%;
  width: 8px;
  height: 8px;
  background: var(--green);
}
.status span.offline::before {
  background: var(--amber);
}
.inner {
  display: grid;
  grid-template-columns: 27% minmax(0, 1fr);
  gap: 5%;
}
.work {
  position: relative;
  min-width: 0;
}
.back {
  position: absolute;
  top: 3px;
  left: 0;
  padding: 0;
  width: 46px;
  background: var(--card);
  border-radius: 50%;
}
footer {
  justify-content: space-between;
  margin-top: 44px;
  font-size: 14px;
  color: var(--soft);
}
@media (max-width: 1060px) {
  header nav button {
    padding-inline: 13px;
  }
  h1 {
    font-size: 20px;
  }
  .status {
    font-size: 13px;
  }
}
@media (max-width: 850px) {
  header {
    grid-template-columns: 1fr auto;
    padding: 16px 0 26px;
    gap: 16px;
  }
  header nav {
    grid-area: 2/1/3/-1;
    gap: 0;
  }
  header nav button {
    flex: 1 1 auto;
    font-size: 14px;
    padding: 0 3px;
    white-space: normal;
    overflow-wrap: anywhere;
  }
  header nav button :deep(svg) {
    display: none;
  }
  .inner {
    display: block;
  }
  .back {
    width: 36px;
    min-height: 36px;
    top: 0;
  }
  img {
    width: 30px;
  }
  footer {
    margin-top: 30px;
    font-size: 12px;
  }
}
@media (max-width: 380px) {
  header nav button {
    font-size: 12px;
  }
  .status {
    gap: 4px;
  }
}
</style>
