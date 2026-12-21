<script setup lang="ts">
import { ref } from 'vue'
import type { ClockFace } from './display'
import Arrow from './Arrow.vue'
import Comparison from './Comparison.vue'
import WhatsNew from './WhatsNew.vue'
import EndLinks from './EndLinks.vue'
import Chapters from './Chapters.vue'
import Assembly from './Assembly.vue'
import { usePromo } from './usePromo'
import './promo.css'

const face = ref<ClockFace>('analog')
const brightness = ref(90)
const { text, news, ru, href, alternate } = usePromo()
</script>

<template>
  <main class="air">
    <div class="assembly-track">
      <div class="pin">
        <Assembly :face="face" :brightness="brightness" />
        <div class="scene-slot intro-slot">
          <section class="poster">
            <header class="mast">
              <h1>
                Qingping Air Monitor
                <span>{{ text.intro.firmware }} {{ news?.version }}</span>
              </h1>
              <nav class="language" :aria-label="text.nav.language">
                <a :href="alternate(false)" lang="en" :aria-current="!ru ? 'page' : undefined">EN</a> /
                <a :href="alternate(true)" lang="ru" :aria-current="ru ? 'page' : undefined">RU</a>
              </nav>
            </header>
            <div class="directory">
              <div class="overview">
                <h2>{{ text.intro.overview }}</h2>
                <p>{{ text.intro.description }}</p>
              </div>
              <nav class="destinations" :aria-label="text.intro.actions">
                <a class="install" :href="href('setup')">{{ text.intro.install }} <Arrow /></a>
                <div class="shortcuts">
                  <a href="#compare">{{ text.intro.compare }}</a>
                  <a :href="href('docs')">{{ text.nav.documentation }}</a>
                  <a v-if="news" href="#whats-new">{{ text.nav.whatsNew }}</a>
                </div>
              </nav>
            </div>
          </section>
        </div>
        <Chapters v-model:face="face" v-model:brightness="brightness" />
      </div>
    </div>
    <Comparison />
    <WhatsNew v-if="news" :release="news" />
    <EndLinks />
  </main>
</template>
