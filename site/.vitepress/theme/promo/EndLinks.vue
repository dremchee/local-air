<script setup lang="ts">
import { repository } from '../../repository'
import Arrow from './Arrow.vue'
import { usePromo } from './usePromo'

const { text, href } = usePromo()
</script>

<template>
  <footer class="end">
    <div>
      <h2>{{ text.footer.title }}</h2>
      <p>{{ text.footer.requirements }}</p>
    </div>
    <div>
      <a class="action" :href="href('install')">{{ text.footer.action }} <Arrow /></a>
      <p>{{ text.footer.trial }}</p>
    </div>
    <nav class="row">
      <a :href="href()">Local Air</a>
      <a :href="href('docs')">{{ text.nav.documentation }}</a>
      <a :href="href('compare')">{{ text.footer.compare }}</a>
      <a :href="repository" target="_blank" rel="noopener noreferrer">GitHub <Arrow /></a>
    </nav>
  </footer>
</template>
