<script setup lang="ts">
import { usePromo } from './usePromo'
import EndLinks from './EndLinks.vue'
import './promo.css'

defineProps<{ section: 'home' | 'home-assistant' | 'developers' }>()
const { text, alternate, href, ru } = usePromo()
</script>

<template>
  <main class="air">
    <nav class="guide-nav row" :aria-label="text.nav.guides">
      <a :href="href()">← Local Air</a>
      <a :href="href('home')" :aria-current="section === 'home' ? 'page' : undefined">{{ text.nav.home }}</a>
      <a :href="href('home-assistant')" :aria-current="section === 'home-assistant' ? 'page' : undefined">Home Assistant</a>
      <a :href="href('developers')" :aria-current="section === 'developers' ? 'page' : undefined">{{ text.nav.developers }}</a>
      <a :href="href('docs')">{{ text.nav.docs }}</a>
      <a :href="alternate(!ru)" :lang="ru ? 'en' : 'ru'">{{ text.nav.otherLabel }}</a>
    </nav>
    <article class="guide">
      <slot />
    </article>
    <EndLinks />
  </main>
</template>
