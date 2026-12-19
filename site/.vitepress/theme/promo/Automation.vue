<script setup lang="ts">
import Arrow from './Arrow.vue'
import { ref } from 'vue'
import Guide from './Guide.vue'
import { usePromo } from './usePromo'

const { guides, text, href } = usePromo()
const warming = ref(true)
</script>

<template>
  <Guide section="home-assistant">
    <div>
      <h1>{{ guides.automation.title }}</h1>
      <p>{{ guides.automation.intro }}</p>
      <a class="more" :href="href('mqtt/home-assistant')">{{ guides.automation.setup }} <Arrow /></a>
    </div>
    <figure class="example">
      <div class="switches">
        <button :aria-pressed="warming" @click="warming = true">{{ guides.automation.warming }}</button>
        <button :aria-pressed="!warming" @click="warming = false">{{ guides.automation.ready }}</button>
      </div>
      <dl class="readings">
        <dt>CO₂</dt><dd aria-live="polite">{{ warming ? guides.automation.unavailable : '628 ppm' }}</dd>
        <dt>PM2.5</dt><dd>{{ text.readings.pm25 }}</dd>
        <dt>tVOC</dt><dd>82 ppb</dd>
        <dt>{{ text.readings.temperature }}</dt><dd>{{ text.readings.degrees }}</dd>
        <dt>{{ text.readings.humidity }}</dt><dd>47 %</dd>
      </dl>
      <figcaption>{{ guides.automation.caption }}</figcaption>
    </figure>
    <div>
      <h2>{{ guides.automation.wait }}</h2>
      <p>{{ guides.automation.sensors }}</p>
      <a class="more" :href="href('mqtt/messages')">{{ guides.automation.topics }} <Arrow /></a>
    </div>
    <div>
      <h2>{{ guides.automation.existing }}</h2>
      <p>{{ guides.automation.qingping }}</p>
      <a class="more" :href="href('mqtt/qingping')">{{ guides.automation.compare }} <Arrow /></a>
    </div>
  </Guide>
</template>
