<script setup lang="ts">
import { computed, shallowRef } from 'vue';

import { makeCard } from '../readings';
import { useStation } from '../station';
import HistoryDialog from './HistoryDialog.vue';

const { words, preview, readings, feed, retryFeed, metric } = useStation();
const selected = shallowRef<number | null>(null);
const motion = shallowRef(false);
const selectedCard = computed(() => cards.value.find((card) => card.index === selected.value));
const feedLabel = computed(() =>
  feed.value === 'offline'
    ? words.value.MqttDisconnected
    : !feed.value
      ? words.value.MqttChecking
      : preview
        ? words.value.WebDemoValues
        : words.value.MqttConnected,
);
const cards = computed(() =>
  readings.value.length ? [2, 0, 1, 4, 3].map((index) => makeCard(readings.value[index], index)) : [],
);
function showHistory(index: number, event: MouseEvent) {
  motion.value = event.detail > 0;
  selected.value = index;
}
</script>
<template>
  <section id="overview">
    <div class="heading">
      <h2>{{ words.WebIndoorAir }}</h2>
      <span class="connection" role="status" :data-state="feed">{{ feedLabel }}</span>
    </div>
    <div class="unavailable" v-show="feed === 'offline'">
      <p>{{ words.WebError }}</p>
      <button type="button" class="primary" @click="retryFeed">{{ words.Retry }}</button>
    </div>
    <div class="readings">
      <template v-for="card in cards" :key="card.index">
        <div class="reading">
          <button
            type="button"
            class="tile"
            aria-haspopup="dialog"
            :data-sensor="card.index"
            @click="showHistory(card.index, $event)"
          >
            <span class="name">{{ metric(card.index) }}</span>
            <span class="shortcut" v-show="card.index === 2">{{ words.History }}</span>
            <span class="value">
              <strong>{{ card.display || '—' }}</strong>
              <span>{{ card.unit }}</span>
            </span>
            <span class="caption">{{ card.label }}</span>
            <span class="scale" aria-hidden="true">
              <template v-for="band in card.scale" :key="band.range">
                <span :style="{ '--tone': band.color }" :class="band.current ? 'current' : ''"></span>
              </template>
            </span>
          </button>
        </div>
      </template>
    </div>
    <HistoryDialog
      v-if="selected !== null"
      :chart-sensor="selected"
      :live-card="selectedCard"
      :animate-open="motion"
      @close="selected = null"
    />
  </section>
</template>

<style scoped>
.connection {
  display: flex;
  align-items: center;
  gap: 8px;
  color: var(--soft);
  font-size: 0.94rem;
}
.connection::before {
  content: '';
  height: 8px;
  width: 8px;
  background: currentColor;
  border-radius: 50%;
}
.connection[data-state='online'] {
  color: var(--green);
}
.connection[data-state='offline'] {
  color: var(--amber);
}
.unavailable {
  display: flex;
  flex-wrap: wrap;
  gap: 16px;
  align-items: center;
  justify-content: space-between;
}
.readings {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 16px;
}
.reading:first-of-type {
  grid-column: 1 / -1;
}
.tile {
  width: 100%;
  height: 100%;
  text-align: left;
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
  grid-template-rows: auto auto 1fr auto;
  align-content: start;
  gap: 8px;
  margin: 0;
  padding: 20px 24px 24px;
  border-radius: 20px;
  overflow-wrap: anywhere;
  font-weight: 450;
}
.shortcut {
  color: var(--soft);
  font-size: 0.9rem;
  grid-area: 1 / 2;
  padding-right: 22px;
}
.tile::after {
  justify-self: end;
  content: '';
  grid-area: 1 / 2;
  height: 18px;
  width: 18px;
  background: var(--chevron) center / contain no-repeat;
  transform: rotate(-90deg);
  opacity: 0.75;
}
.name {
  font-weight: 550;
  font-size: 1.1rem;
}
.value,
.caption,
.scale {
  grid-column: 1 / -1;
}
.value {
  display: flex;
  align-items: baseline;
  gap: 8px;
  flex-wrap: wrap;
  color: var(--soft);
  line-height: 1.15;
}
.value strong {
  color: var(--ink);
  font-size: 2.45rem;
  font-weight: 550;
  letter-spacing: -0.035em;
}
:where(.reading:first-of-type) .value strong {
  font-size: 3.8rem;
}
.caption {
  color: var(--soft);
  font-size: 0.96rem;
}
.scale {
  display: flex;
  gap: 5px;
  margin-top: 10px;
}
.scale span {
  flex: 1;
  border-radius: 4px;
  height: 6px;
  background: color-mix(in srgb, var(--tone), white 30%);
  opacity: 0.24;
  transition:
    opacity 180ms ease,
    transform 230ms var(--ease-out);
}
.scale span.current {
  opacity: 1;
  transform: scaleY(1.45);
}
@media (prefers-reduced-motion: no-preference) {
  .reading {
    animation: reading-in 240ms var(--ease-out) backwards;
  }
  .reading:nth-child(n + 2) {
    animation-delay: 35ms;
  }
  .reading:nth-child(n + 4) {
    animation-delay: 70ms;
  }
  @keyframes reading-in {
    from {
      opacity: 0;
      transform: translateY(6px);
    }
  }
}
@media (max-width: 550px) {
  .readings {
    gap: 12px;
  }
  .tile {
    padding: 15px 14px 18px;
  }
  .name {
    font-size: 0.95rem;
  }
  .value {
    gap: 4px;
    font-size: 0.84rem;
  }
  .value strong {
    font-size: 1.85rem;
  }
  :where(.reading:first-of-type) .value strong {
    font-size: 2.85rem;
  }
  .caption,
  .connection {
    font-size: 0.85rem;
  }
}
@media (max-width: 374px) {
  .readings {
    grid-template-columns: 1fr;
  }
}
</style>
