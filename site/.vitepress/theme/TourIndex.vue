<script setup lang="ts">
import { useData, withBase } from 'vitepress'
import { computed } from 'vue'
import { tour } from '../tour'

const { localeIndex } = useData()
const ru = computed(() => localeIndex.value === 'ru')

function link(slug: string) {
  return withBase((ru.value ? '/ru/' : '/') + 'interface/' + slug + '.html')
}
</script>

<template>
  <nav class="tour" :aria-label="ru ? 'Разделы обзора' : 'Tour chapters'">
    <a v-for="topic in tour" :key="topic.slug" :href="link(topic.slug)">
      <img :src="withBase('/screens/cgs1-' + topic.image + '.png')" width="72" height="72" alt="">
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
  align-items: center;
  gap: 14px;
  padding: 16px 0;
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
.tour img { flex: none; border-radius: 4px; }
.tour span span {
  display: block;
  margin-top: 4px;
  font-size: 14px;
  font-weight: 400;
  color: var(--vp-c-text-2);
}
</style>
