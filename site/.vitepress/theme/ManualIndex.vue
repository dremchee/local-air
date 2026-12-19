<script setup lang="ts">
import { computed } from 'vue'
import { useData, withBase, type DefaultTheme } from 'vitepress'
import drawing from '../../../assets/plates/cgs1.png'

const { theme, localeIndex, frontmatter } = useData<DefaultTheme.Config>()
const ru = computed(() => localeIndex.value === 'ru')
const root = computed(() => ru.value ? '/ru/' : '/')
const groups = computed(() => Array.isArray(theme.value.sidebar) ? theme.value.sidebar : [])
</script>

<template>
  <main class="manual">
    <header>
      <div>
        <h1>{{ ru ? 'Документация' : 'Documentation' }}</h1>
        <p>{{ frontmatter.description }}</p>
        <InstallerDownload />
        <a :href="withBase(root + 'install.html')">
          {{ ru ? 'Установка по USB' : 'Install over USB' }}
          <svg class="direction" viewBox="0 0 16 16" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="1.25">
            <path d="M2 14 14 2M3 2h11v11" />
          </svg>
        </a>
      </div>
      <a class="device" :href="withBase(root + 'interface.html')"
        :aria-label="ru ? 'Обзор интерфейса CGS1 с демоданными' : 'CGS1 touchscreen tour with sample readings'">
        <svg viewBox="0 0 1316 1195" aria-hidden="true">
          <image :href="drawing" width="1316" height="1195" />
          <!-- Align the display preview with the LCD opening in the product drawing. -->
          <image class="lcd" :href="withBase('/screens/cgs1-indoor.png')"
            width="720" height="720" transform="matrix(.843 .043 -.161 .965 282 163)" />
        </svg>
      </a>
    </header>
    <nav :aria-label="ru ? 'Содержание' : 'Contents'">
      <section v-for="(group, index) in groups" :key="group.text">
        <span class="number" aria-hidden="true">{{ String(index + 1).padStart(2, '0') }}</span>
        <div>
          <h2>{{ group.text }}</h2>
          <template v-for="item in group.items" :key="item.link">
            <a v-if="item.link && item.link !== root + 'docs'" :href="withBase(item.link + '.html')">
              <span>{{ item.text }}</span>
              <svg class="direction" viewBox="0 0 16 16" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="1.25">
                <path d="M1 8h14M9 2l6 6-6 6" />
              </svg>
            </a>
          </template>
        </div>
      </section>
    </nav>
    <aside><slot /></aside>
  </main>
</template>

<style scoped>
.manual {
  max-width: 1440px;
  margin: auto;
  padding: 0 4%;
  font-weight: 380;
  color: var(--vp-c-text-1);
}
header {
  display: grid;
  grid-template-columns: minmax(0, 1fr) 30%;
  gap: 3%;
  align-items: center;
  padding: clamp(38px, 4vw, 72px) 0;
}
h1, .number {
  font: 400 min(8.1vw, 96px)/1 var(--manual-display);
  letter-spacing: -.04em;
  color: var(--manual-silver);
}
header p {
  max-width: 46ch;
  margin: 24px 0 12px;
  font-size: clamp(17px, 1.5vw, 22px);
  line-height: 1.5;
  text-wrap: pretty;
}
header a, h2 {
  font-size: clamp(16px, 1.48vw, 22px);
  text-transform: uppercase;
  font-weight: 550;
  letter-spacing: .012em;
}
header a { display: inline-block; padding: 10px 0; }
.direction { display: inline-block; flex: none; width: .8em; height: .8em; }
header .direction { margin-left: .25em; }
section .direction { opacity: 0; }
section a:is(:hover, :focus-visible) .direction { opacity: 1; }
.device {
  width: 100%;
  padding: 0;
  max-width: 352px;
  justify-self: center;
  mix-blend-mode: darken;
}
.device svg { width: 100%; clip-path: inset(.5%); }
.device image { filter: grayscale(1) invert(1) contrast(1.12); }
.dark .device { mix-blend-mode: lighten; }
.dark .device image { filter: grayscale(1); }
.device:is(:hover, :focus-visible) .lcd { filter: none; }
@media (prefers-reduced-motion: no-preference) {
  .lcd { transition: filter .18s ease-out; }
  .direction { transition: opacity .16s, transform .22s ease-out; }
  header a:is(:hover, :focus-visible) .direction { transform: translate(.14em, -.14em); }
  section a:is(:hover, :focus-visible) .direction { transform: translateX(.22em); }
}
nav {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  column-gap: 7%;
}
section {
  display: grid;
  grid-template-columns: 24% 1fr;
  align-items: start;
  border-top: 1px solid var(--vp-c-divider);
  padding: 32px 0 40px;
}
.number { font-size: min(6.4vw, 92px); line-height: .86; }
h2 { margin: 1px 0 12px; line-height: 1.2; }
section a {
  display: flex;
  align-items: center;
  gap: .5em;
  width: fit-content;
  max-width: 100%;
  padding: 6px 0;
  line-height: 1.4;
  font-size: clamp(16px, 1.32vw, 20px);
}
a:hover, a:focus-visible, aside :deep(a) {
  text-decoration: underline;
  text-underline-offset: .22em;
  text-decoration-thickness: 1px;
  color: var(--vp-c-brand-1);
}
aside {
  border-top: 1px solid var(--vp-c-divider);
  padding: 32px 0 56px;
  color: var(--vp-c-text-2);
  line-height: 1.6;
}
aside :deep(p) { max-width: 78ch; }
aside :deep(strong) { color: var(--vp-c-text-1); }
@media (max-width: 760px) {
  .manual { padding: 0 5%; }
  header { grid-template-columns: 1fr; gap: 20px; padding: 34px 0 26px; }
  h1 { font-size: 11.3vw; }
  header p { margin: 16px 0 8px; }
  .device { width: clamp(160px, 52vw, 240px); }
  nav { grid-template-columns: minmax(0, 1fr); }
  section { padding: 24px 0; }
  section a { min-height: 44px; padding: 9px 0; }
  .number { font-size: min(14vw, 70px); }
}
@media (hover: none) {
  section .direction { display: none; }
}
</style>
