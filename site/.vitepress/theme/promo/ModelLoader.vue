<script setup lang="ts">
import { usePromo } from './usePromo'
const { t } = usePromo()
</script>

<template>
  <div class="model-loader" role="progressbar" :aria-label="t('Loading model', 'Загрузка модели')" />
</template>

<style scoped>
.model-loader {
  position: absolute;
  inset: 0;
  margin: auto;
  width: clamp(86px, 9cqw, 144px);
  height: 2px;
  background: #3b3b3b;
}
.model-loader::after {
  content: '';
  display: block;
  width: 25%;
  height: 100%;
  background: #dedede;
  transform: translateX(150%);
}
@media (prefers-reduced-motion: no-preference) {
  .model-loader::after { animation: scan 1s ease-in-out infinite alternate; }
  @keyframes scan {
    from { transform: translateX(0); }
    to { transform: translateX(300%); }
  }
}
</style>
