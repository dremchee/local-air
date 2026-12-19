<script setup lang="ts">
import { ChartColumnIncreasing, CloudSun, Gauge, Keyboard, Monitor, Pointer, SlidersHorizontal, Wifi } from '@lucide/vue'
import { useData, withBase } from 'vitepress'
import { computed, type Component } from 'vue'
import { tour } from '../tour'

const icons: Record<string, Component> = {
  navigation: Pointer,
  history: ChartColumnIncreasing,
  readings: Gauge,
  settings: SlidersHorizontal,
  weather: CloudSun,
  display: Monitor,
  setup: Keyboard,
  diagnostics: Wifi,
}

const { localeIndex } = useData()
const ru = computed(() => localeIndex.value === 'ru')

function link(slug: string) {
  return withBase((ru.value ? '/ru/' : '/') + 'interface/' + slug + '.html')
}
</script>

<template>
  <nav class="tour" :aria-label="ru ? 'Разделы обзора' : 'Tour chapters'">
    <a v-for="topic in tour" :key="topic.slug" :href="link(topic.slug)">
      <component :is="icons[topic.slug]" class="tour-icon" :size="28" :stroke-width="1.5" aria-hidden="true" />
      <span>
        <strong>{{ ru ? topic.ru : topic.en }}</strong>
        <span>{{ ru ? topic.summaryRu : topic.summary }}</span>
      </span>
    </a>
  </nav>
</template>

<style scoped>
.tour {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(100%, 294px), 1fr));
  gap: 0 24px;
  margin: 24px 0;
}
.tour a {
  display: flex;
  align-items: flex-start;
  gap: 16px;
  padding: 20px 0;
  border-top: 1px solid var(--vp-c-divider);
  text-decoration: none;
  color: var(--vp-c-text-1);
  line-height: 1.35;
  transition: color .15s;
}
.tour a:hover, .tour a:focus-visible {
  color: var(--vp-c-brand-1);
}
.tour a:is(:hover, :focus-visible) strong {
  text-decoration: underline;
  text-underline-offset: .2em;
  text-decoration-thickness: 1px;
}
.tour-icon { flex: none; margin-top: 1px; }
.tour span span {
  display: block;
  margin-top: 4px;
  font-size: 14px;
  font-weight: 400;
  color: var(--vp-c-text-2);
}
</style>
