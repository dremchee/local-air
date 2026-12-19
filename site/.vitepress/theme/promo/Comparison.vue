<script setup lang="ts">
import { hardwareFacts } from './facts'
import Arrow from './Arrow.vue'
import { usePromo } from './usePromo'

const { text, href } = usePromo()
const differences = [
  { key: 'phone', link: 'home' },
  { key: 'automation', link: 'home-assistant' },
  { key: 'data', link: 'developers' },
  { key: 'vendor', link: 'ota' },
] as const
</script>

<template>
  <section id="compare" class="differences" aria-labelledby="compare-title">
    <header class="mast">
      <h2 id="compare-title">{{ text.compare.title }}</h2>
      <span class="index" aria-hidden="true">06</span>
    </header>
    <div class="compare-head" aria-hidden="true">
      <span></span><span>{{ text.stock }}</span><span>Local Air</span>
    </div>
    <div v-for="item in differences" :key="item.link" class="difference">
      <h3><a :href="href(item.link)">{{ text.compare[item.key].task }} <Arrow /></a></h3>
      <p><strong>{{ text.stock }}</strong> {{ text.compare[item.key].stock }}</p>
      <p><strong>Local Air</strong> {{ text.compare[item.key].local }}</p>
    </div>
    <p class="network">{{ text.compare.network }}</p>
    <details class="hardware-list">
      <summary>
        <span>{{ text.compare.hardware }}</span>
        <svg aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5">
          <path d="M3 7.5 12 16.5 21 7.5" />
        </svg>
      </summary>
      <dl>
        <div v-for="note in hardwareFacts" :key="note.id">
          <dt>{{ text.hardware[note.id].title }}</dt>
          <dd>{{ text.hardware[note.id].detail }}</dd>
        </div>
      </dl>
    </details>
  </section>
</template>
