<script setup lang="ts">
import Arrow from './Arrow.vue'
import Comparison from './Comparison.vue'
import EndLinks from './EndLinks.vue'
import Chapters from './Chapters.vue'
import Assembly from './Assembly.vue'
import { usePromo } from './usePromo'
import './promo.css'

const { t, ru, href, alternate } = usePromo()
</script>

<template>
  <main class="air">
    <div class="assembly-track">
      <div class="pin">
        <Assembly />
        <div class="scene-slot intro-slot">
          <section class="poster">
            <header class="mast">
              <h1><b>CGS1</b> <span>{{ t('Local Air', 'Прошивка') }}<br>{{ t('Firmware', 'Local Air') }}</span></h1>
              <span class="index" aria-hidden="true">01</span>
            </header>
            <div class="directory">
              <div>
                <h2>{{ t('Overview', 'Обзор') }}</h2>
                <p>{{ t('Control your CGS1 from a browser on your home network.', 'Управляйте CGS1 из браузера в домашней сети.') }}</p>
              </div>
              <nav aria-labelledby="guides">
                <h2 id="guides">{{ t('Guides', 'Руководства') }}</h2>
                <div class="row">
                  <a :href="href('home')">{{ t('For home', 'Для дома') }}</a>
                  <a :href="href('home-assistant')">Home Assistant</a>
                  <a :href="href('developers')">{{ t('Developers', 'Разработчикам') }}</a>
                </div>
              </nav>
              <a href="#compare" class="jump">
                <h2>{{ t('Compare', 'Сравнить') }} <Arrow down /></h2>
                <p>{{ t('Stock firmware and Local Air', 'Штатная прошивка и Local Air') }}</p>
              </a>
              <div>
                <h2><a :href="href('docs')">{{ t('Documentation', 'Документация') }} <Arrow /></a></h2>
                <div class="row">
                  <a :href="href('install')">{{ t('Installation', 'Установка') }}</a>
                  <nav aria-label="Language">
                    <a :href="alternate(false)" lang="en" :aria-current="!ru ? 'page' : undefined">EN</a> /
                    <a :href="alternate(true)" lang="ru" :aria-current="ru ? 'page' : undefined">RU</a>
                  </nav>
                </div>
              </div>
            </div>
          </section>
        </div>
        <Chapters />
      </div>
    </div>
    <Comparison />
    <EndLinks />
  </main>
</template>
