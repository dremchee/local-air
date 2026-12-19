<script setup lang="ts">
import { useData } from 'vitepress'
import { repository } from '../repository'

const { localeIndex } = useData()
const tag = 'v0.1.0-preview.1'
const installer = `${repository}/releases/download/${tag}/local-air-macos-arm64.zip`
</script>

<template>
  <div class="installer">
    <a class="download" :href="installer">
      <svg aria-hidden="true" viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.5">
        <path d="M10 1v12m-5-5 5 5 5-5M2 14v4h16v-4" />
      </svg>
      {{ localeIndex === 'ru' ? 'Скачать установщик' : 'Download installer' }}
      <span class="visually-hidden"> macOS · Apple Silicon · ZIP</span>
    </a>
    <div class="platform">
      macOS · Apple Silicon · ZIP
      <a :href="`${repository}/releases/tag/${tag}`">0.1.0 Preview 1</a>
    </div>
  </div>
</template>

<style scoped>
.installer {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 12px 20px;
  margin: 20px 0 8px;
}
.installer a.download {
  display: inline-flex;
  align-items: center;
  gap: 12px;
  padding: 14px 18px;
  font-size: 16px;
  font-weight: 550;
  line-height: 1.25;
  background: var(--vp-button-brand-bg);
  color: var(--vp-button-brand-text);
  border-radius: 4px;
  text-decoration: none;
}
.installer a.download:hover {
  background: var(--vp-button-brand-hover-bg);
  color: var(--vp-button-brand-hover-text);
}
.download svg { width: 18px; height: 18px; flex: none; }
.platform { color: var(--vp-c-text-2); font-size: 14px; line-height: 1.5; }
.platform a { display: block; width: fit-content; text-decoration: underline; text-underline-offset: .2em; }
.visually-hidden { position: absolute; clip-path: inset(50%); width: 1px; height: 1px; overflow: hidden; }
</style>
