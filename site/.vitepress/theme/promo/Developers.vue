<script setup lang="ts">
import Arrow from './Arrow.vue'
import { computed, ref } from 'vue'
import Guide from './Guide.vue'
import { usePromo } from './usePromo'

const { guides, href } = usePromo()
const paths = ['state', 'history/24h', 'history/display/30d']
const selected = ref(0)
const command = computed(() => 'curl -fsS http://127.0.0.1:8787/v1/' + paths[selected.value])
const copied = ref('')
async function copy() {
  const value = command.value
  try {
    await navigator.clipboard.writeText(value)
    if (command.value === value) copied.value = 'ok'
  } catch {
    copied.value = 'manual'
  }
}
</script>

<template>
  <Guide section="developers">
    <div>
      <h1>{{ guides.developers.title }}</h1>
      <p>{{ guides.developers.intro }}</p>
      <a class="more" :href="href('reference/collector')">{{ guides.developers.reference }} <Arrow /></a>
    </div>
    <figure class="example">
      <div class="switches">
        <button v-for="(label, i) in [guides.developers.state, guides.day, guides.month]" :key="i"
          :aria-pressed="selected === i" @click="selected = i; copied = ''">{{ label }}</button>
      </div>
      <code aria-live="polite">{{ command }}</code>
      <button class="more" @click="copy">{{ copied === 'ok' ? guides.developers.copied : guides.developers.copy }}</button>
      <figcaption role="status">{{ copied === 'manual' ? guides.developers.manual : guides.developers.example }}</figcaption>
    </figure>
    <div>
      <h2>{{ guides.developers.monitor }}</h2>
      <p>{{ guides.developers.access }}</p>
      <a class="more" :href="href('reference/web-api')">{{ guides.developers.authentication }} <Arrow /></a>
    </div>
    <div>
      <h2>{{ guides.developers.build }}</h2>
      <p>{{ guides.developers.instructions }}</p>
      <div class="row">
        <a class="more" :href="href('build')">{{ guides.developers.buildGuide }} <Arrow /></a>
        <a class="more" :href="href('signing')">{{ guides.developers.signing }} <Arrow /></a>
      </div>
    </div>
  </Guide>
</template>
