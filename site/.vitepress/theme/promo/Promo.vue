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
              <h1><b>CGS1</b> <span>{{ text.intro.name }}<br>{{ text.intro.subtitle }}</span></h1>
              <span class="index" aria-hidden="true">01</span>
            </header>
            <div class="directory">
              <div>
                <h2>{{ text.intro.overview }}</h2>
                <p>{{ text.intro.description }}</p>
              </div>
              <nav aria-labelledby="guides">
                <h2 id="guides">{{ text.nav.guides }}</h2>
                <div class="row">
                  <a :href="href('home')">{{ text.nav.home }}</a>
                  <a :href="href('home-assistant')">Home Assistant</a>
                  <a :href="href('developers')">{{ text.nav.developers }}</a>
                </div>
              </nav>
              <a href="#compare" class="jump">
                <h2>{{ text.intro.compare }} <Arrow down /></h2>
                <p>{{ text.intro.comparison }}</p>
              </a>
              <div>
                <h2><a :href="href('docs')">{{ text.nav.documentation }} <Arrow /></a></h2>
                <div class="row">
                  <a :href="href('setup')">{{ text.nav.install }}</a>
                  <a v-if="news" href="#whats-new">{{ text.nav.whatsNew }}</a>
                  <nav :aria-label="text.nav.language">
                    <a :href="alternate(false)" lang="en" :aria-current="!ru ? 'page' : undefined">EN</a> /
                    <a :href="alternate(true)" lang="ru" :aria-current="ru ? 'page' : undefined">RU</a>
                  </nav>
                </div>
              </div>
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
