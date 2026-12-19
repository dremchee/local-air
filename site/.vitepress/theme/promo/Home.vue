<script setup lang="ts">
import Arrow from './Arrow.vue'
import { ref, watchEffect } from 'vue'
import { drawDisplay } from './display'
import { usePromo } from './usePromo'
import Guide from './Guide.vue'

const { guides, text, href } = usePromo()
const screens = ['now', 'day', 'month'] as const
const selected = ref(0)
const lcd = ref<HTMLCanvasElement>()
watchEffect(() => {
  if (lcd.value) drawDisplay(lcd.value, selected.value, text.value.readings)
})
</script>

<template>
  <Guide section="home">
    <div>
      <h1>{{ guides.home.title }}</h1>
      <p>{{ guides.home.intro }}</p>
      <a class="more" :href="href('interface/history')">{{ guides.home.explore }} <Arrow /></a>
    </div>
    <figure class="example">
      <div class="switches">
        <button v-for="(id, i) in screens" :key="id" :aria-pressed="selected === i" @click="selected = i">{{ guides[id] }}</button>
      </div>
      <canvas ref="lcd" class="display" width="720" height="720" role="img"
        :aria-label="guides.home.diagram + guides[screens[selected]]" />
      <figcaption>{{ guides.home.caption }}</figcaption>
    </figure>
    <div>
      <h2>{{ guides.home.phone }}</h2>
      <p>{{ guides.home.login }}</p>
      <a class="more" :href="href('web#login')">{{ guides.home.connect }} <Arrow /></a>
    </div>
    <div>
      <h2>{{ guides.home.history }}</h2>
      <p>{{ guides.home.archive }}</p>
      <a class="more" :href="href('backup#download-a-copy')">{{ guides.home.save }} <Arrow /></a>
    </div>
  </Guide>
</template>
