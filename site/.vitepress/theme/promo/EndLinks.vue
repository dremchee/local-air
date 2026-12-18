<script setup lang="ts">
import { repository } from '../../repository'
import Arrow from './Arrow.vue'
import { usePromo } from './usePromo'

const { t, href } = usePromo()
</script>

<template>
  <footer class="end">
    <div>
      <h2>{{ t('Before you install', 'Перед установкой') }}</h2>
      <p>{{ t(
        'This preview targets a first-generation CGS1 with a Senseair S8, stock firmware 4.1.8_0287 and root access over ADB. A first install on an untouched device still needs field testing.',
        'Предварительная версия для CGS1 первой ревизии с Senseair S8, прошивкой 4.1.8_0287 и root-доступом по ADB. Первую установку на прибор с завода ещё предстоит проверить на практике.'
      ) }}</p>
    </div>
    <div>
      <a class="action" :href="href('install')">{{ t('Try one boot over USB', 'Пробный запуск по USB') }} <Arrow /></a>
      <p>{{ t('Run keep during the trial to stay on Local Air. Otherwise the next restart restores the previous interface.', 'Чтобы оставить Local Air, выполните keep во время пробного запуска. Иначе при перезагрузке вернётся прежний интерфейс.') }}</p>
    </div>
    <nav class="row">
      <a :href="href()">Local Air</a>
      <a :href="href('docs')">{{ t('Documentation', 'Документация') }}</a>
      <a :href="href('compare')">{{ t('Full comparison', 'Подробное сравнение') }}</a>
      <a :href="repository" target="_blank" rel="noopener noreferrer">GitHub <Arrow /></a>
    </nav>
  </footer>
</template>
