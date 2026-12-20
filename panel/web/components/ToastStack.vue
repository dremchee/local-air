<script setup lang="ts">
import { CircleCheck, CircleX, Info, TriangleAlert, X } from '@lucide/vue';

import { useStation } from '../station';

const marks = { success: CircleCheck, error: CircleX, warning: TriangleAlert, info: Info };
const { toast, words, busy, operation } = useStation();
</script>
<template>
  <div class="stack">
    <template v-for="item in toast.items" :key="item.id">
      <div
        class="toast"
        :data-kind="item.kind"
        @mouseenter="toast.pause(item.id, 'hover', true)"
        @mouseleave="toast.pause(item.id, 'hover', false)"
        @focusin="toast.pause(item.id, 'focus', true)"
        @focusout="toast.pause(item.id, 'focus', false)"
      >
        <component :is="marks[item.kind]" class="icon mark" aria-hidden="true" />
        <div>
          <p :role="item.kind === 'error' ? 'alert' : 'status'">{{ words[item.key] }}</p>
          <button
            type="button"
            class="action"
            v-if="item.action"
            :disabled="busy"
            :aria-busy="item.action === 'WebReload' && operation === 'reload'"
            @click="toast.act(item)"
          >
            {{ words[item.action] }}
          </button>
        </div>
        <button type="button" class="close" :aria-label="words.WebDismiss" @click="toast.dismiss(item.id)">
          <X class="icon" aria-hidden="true" />
        </button>
      </div>
    </template>
  </div>
</template>

<style scoped>
.stack {
  position: fixed;
  z-index: 5;
  inset-inline: 16px;
  bottom: calc(20px + env(safe-area-inset-bottom));
  margin-inline: auto;
  width: fit-content;
  max-width: min(420px, 100% - 32px);
  max-height: 80dvh;
  overflow-y: auto;
  display: grid;
  gap: 8px;
  pointer-events: none;
  border-radius: 16px;
  filter: drop-shadow(0 6px 16px #0005);
}
.toast {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr) auto;
  align-items: start;
  gap: 12px;
  border-radius: 16px;
  border: 1px solid var(--border);
  padding: 6px 6px 6px 16px;
  background: var(--row);
  overflow-wrap: anywhere;
  pointer-events: auto;
}
.toast p {
  padding: 10px 0;
}
.mark {
  color: var(--focus);
  margin-top: 10px;
}
[data-kind='success'] .mark {
  color: var(--green);
}
[data-kind='warning'] .mark {
  color: var(--amber);
}
[data-kind='error'] .mark {
  color: var(--error);
}
button {
  min-height: 44px;
  padding: 0;
  background: transparent;
}
.action {
  color: var(--focus);
  max-width: 100%;
  text-align: left;
}
.close {
  width: 44px;
}
.close .icon {
  width: 18px;
  color: var(--soft);
}
@media (prefers-reduced-motion: no-preference) {
  .toast {
    animation: toast-in 160ms ease-out;
  }
  @keyframes toast-in {
    from {
      opacity: 0;
      transform: translateY(8px);
    }
  }
}
</style>
