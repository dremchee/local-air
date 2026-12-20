<script setup lang="ts">
import { computed } from 'vue'
import { repository, type Release } from '../../repository'
import Arrow from './Arrow.vue'
import { usePromo } from './usePromo'

const props = defineProps<{ release: Release }>()
const { text, ru } = usePromo()
const summary = computed(() => {
  const summaries: Record<string, string> = text.value.releases.summaries
  return summaries[props.release.version]
})
const published = computed(() => props.release.published && new Intl.DateTimeFormat(
  ru.value ? 'ru' : 'en', { dateStyle: 'long', timeZone: 'UTC' },
).format(new Date(props.release.published)))
</script>

<template>
  <section id="whats-new" class="scales news" aria-labelledby="release-title">
    <div>
      <h2 id="release-title">{{ text.nav.whatsNew }}</h2>
      <div class="row">
        <a :href="repository + '/releases/tag/v' + release.version">Local Air {{ release.version }} <Arrow /></a>
        <time v-if="published" :datetime="release.published">{{ published }}</time>
      </div>
    </div>
    <div>
      <p v-if="summary">{{ summary }}</p>
      <p v-else lang="en">{{ release.notes.replace(/^[-*] /gm, '') }}</p>
      <a :href="repository + '/releases'">{{ text.releases.all }} <Arrow /></a>
    </div>
  </section>
</template>

<style scoped>
.news { padding-block: clamp(32px, 5cqw, 96px); border-top: 1px solid #393939; }
.news h2 { font-size: clamp(30px, 4cqw, 72px); font-weight: 400; line-height: 1.05; letter-spacing: -.04em; }
.news .row { margin-top: 1em; gap: .4em 1.4em; }
.news time, .news p { color: #bababa; }
.news p { margin: 0 0 1em; line-height: 1.5; white-space: pre-line; overflow-wrap: anywhere; }
</style>
