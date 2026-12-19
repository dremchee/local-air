<script setup lang="ts">
import { clockFaces, type ClockFace } from './display'
import Arrow from './Arrow.vue'
import { usePromo } from './usePromo'

const face = defineModel<ClockFace>('face', { required: true })
const brightness = defineModel<number>('brightness', { required: true })
const { text, href } = usePromo()
</script>

<template>
  <div class="scene-slot">
    <section class="chapter privacy illustrated">
      <header class="mast">
        <h2>{{ text.privacy.title }}</h2>
        <span class="index" aria-hidden="true">02</span>
      </header>
      <div class="side-notes">
        <p>
          <svg viewBox="0 0 52 52" aria-hidden="true">
            <ellipse cx="26" cy="10" rx="19" ry="7" />
            <path d="M7 10v31a19 7 0 0 0 38 0V10M7 25a19 7 0 0 0 38 0" />
          </svg>
          <strong>{{ text.privacy.storage }}</strong>{{ text.privacy.storageDetail }}
        </p>
        <p>
          <svg viewBox="0 0 52 52" aria-hidden="true">
            <path d="M6 6l40 40M3 19q3-3 8-5m7-3q17-4 31 8M10 27q4-4 9-5m9-1q8 0 14 6M17 35q8-7 18 0" />
            <circle cx="26" cy="42" r="1.8" />
          </svg>
          <strong>{{ text.privacy.network }}</strong>{{ text.privacy.networkDetail }}
        </p>
      </div>
      <div class="scales">
        <div>
          <h3>{{ text.stock }}</h3>
          <p>{{ text.privacy.stock }}</p>
        </div>
        <div>
          <h3><a :href="href('compare#network')">Local Air <Arrow /></a></h3>
          <p>{{ text.privacy.local }}</p>
        </div>
      </div>
    </section>
  </div>

  <div class="scene-slot">
    <section class="chapter lcd">
      <header class="mast">
        <h2>{{ text.lcd.title }}</h2>
        <span class="index" aria-hidden="true">03</span>
      </header>
      <div class="screen-controls">
        <div class="faces" role="group" :aria-label="text.lcd.style">
          <span aria-hidden="true">{{ text.lcd.style }}</span>
          <button v-for="name in clockFaces" :key="name" type="button"
            :aria-pressed="face === name" @click="face = name">{{ text.lcd[name] }}</button>
        </div>
        <label class="brightness">
          <span>{{ text.lcd.brightness }}</span>
          <strong aria-hidden="true">{{ brightness }}%</strong>
          <input v-model.number="brightness" type="range" min="10" max="100"
            :aria-valuetext="brightness + '%'" :style="{ '--level': (brightness - 10) / .9 + '%' }" />
        </label>
      </div>
      <div class="scales">
        <div>
          <h3>{{ text.lcd.readings }}</h3>
          <p>{{ text.lcd.details }}</p>
        </div>
        <div>
          <h3><a :href="href('interface/display')">{{ text.lcd.settings }} <Arrow /></a></h3>
          <p>{{ text.lcd.options }}</p>
        </div>
      </div>
    </section>
  </div>

  <div class="scene-slot">
    <section class="chapter mqtt">
      <header class="mast">
        <h2>MQTT <span>Home<br>Assistant</span></h2>
        <span class="index" aria-hidden="true">04</span>
      </header>
      <div class="channels">
        <div v-for="([name,value]) in [
          ['CO₂', '628 ppm'], ['PM2.5', text.readings.pm25], ['tVOC','82 ppb'],
          [text.readings.temperature,text.readings.degrees], [text.readings.humidity,'47 %'],
        ]" :key="name">
          <span>{{ name }}</span><strong>{{ value }}</strong>
        </div>
      </div>
      <p class="sample">{{ text.mqtt.caption }}</p>
      <div class="scales">
        <div>
          <h3>{{ text.stock }}</h3>
          <p>{{ text.mqtt.stock }}</p>
        </div>
        <div>
          <h3><a :href="href('home-assistant')">Local Air <Arrow /></a></h3>
          <p>{{ text.mqtt.local }}</p>
        </div>
      </div>
    </section>
  </div>

  <div class="scene-slot">
    <section class="chapter trial illustrated">
      <header class="mast">
        <h2>{{ text.usb.title }}</h2>
        <span class="index" aria-hidden="true">05</span>
      </header>
      <div class="side-notes">
        <p>
          <svg viewBox="0 0 52 52" aria-hidden="true">
            <path d="M15 17V4h22v13M11 17h30v14a7 7 0 0 1-7 7H18a7 7 0 0 1-7-7zM22 38v11m8-11v11M20 9h12" />
          </svg>
          <strong>{{ text.usb.cable }}</strong>{{ text.usb.cableDetail }}
        </p>
        <p>
          <svg viewBox="0 0 52 52" aria-hidden="true">
            <rect x="3" y="6" width="46" height="40" rx="4" />
            <path d="M3 17h46M9 11.5h1m4 0h1m4 0h1M26 23v15m-6-6 6 6 6-6" />
          </svg>
          <strong>{{ text.usb.browser }}</strong>
        </p>
      </div>
      <div class="scales">
        <div>
          <h3>{{ text.usb.connect }}</h3>
          <p>{{ text.usb.instructions }}</p>
        </div>
        <div>
          <h3><a :href="href('install')">{{ text.usb.action }} <Arrow /></a></h3>
          <p>{{ text.usb.confirm }}</p>
        </div>
      </div>
    </section>
  </div>
</template>
