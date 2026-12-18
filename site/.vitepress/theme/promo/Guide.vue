<script setup lang="ts">
import { usePromo } from './usePromo'
import EndLinks from './EndLinks.vue'
import './promo.css'

defineProps<{ section: 'home' | 'home-assistant' | 'developers' }>()
const { t, alternate, href, ru } = usePromo()
</script>

<template>
  <main class="air">
    <nav class="guide-nav row" :aria-label="t('Guides', 'Руководства')">
      <a :href="href()">← Local Air</a>
      <a :href="href('home')" :aria-current="section === 'home' ? 'page' : undefined">{{ t('For home', 'Для дома') }}</a>
      <a :href="href('home-assistant')" :aria-current="section === 'home-assistant' ? 'page' : undefined">Home Assistant</a>
      <a :href="href('developers')" :aria-current="section === 'developers' ? 'page' : undefined">{{ t('Developers', 'Разработчикам') }}</a>
      <a :href="href('docs')">{{ t('Docs', 'Документация') }}</a>
      <a :href="alternate(!ru)" :lang="t('ru', 'en')">{{ t('RU', 'EN') }}</a>
    </nav>
    <article class="guide">
      <slot />
    </article>
    <EndLinks />
  </main>
</template>
