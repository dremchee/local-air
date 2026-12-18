<script setup lang="ts">
import { useStation } from '../station';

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
        <svg class="icon mark" viewBox="0 0 24 24" aria-hidden="true">
          <circle v-show="item.kind !== 'warning'" cx="12" cy="12" r="9.5" />
          <path v-show="item.kind === 'success'" d="m7.8 12 2.8 2.8 5.8-6" />
          <path v-show="item.kind === 'info'" d="M12 7.5v.2M12 11v5" />
          <path
            v-show="item.kind === 'warning'"
            d="M10.3 4a2 2 0 0 1 3.4 0l8 14a2 2 0 0 1-1.7 3H4a2 2 0 0 1-1.7-3zM12 9v4.5m0 3.5v.2"
          />
          <path v-show="item.kind === 'error'" d="m9 9 6 6m0-6-6 6" />
        </svg>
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
          <svg class="icon" viewBox="0 0 24 24" aria-hidden="true"><path d="m6 6 12 12m0-12L6 18" /></svg>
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
