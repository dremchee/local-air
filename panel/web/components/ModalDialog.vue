<script setup lang="ts">
import { onBeforeUnmount, onMounted, useTemplateRef } from 'vue';

import { useStation } from '../station';

const emit = defineEmits<{ close: [] }>();
const { words } = useStation();
const dialog = useTemplateRef<HTMLDialogElement>('dialog');
onMounted(() => dialog.value?.showModal());
onBeforeUnmount(() => dialog.value?.close());

// The backdrop also targets the dialog. Keep padding and drags from the chart inside.
let startedOutside = false;
function outside(event: MouseEvent) {
  const box = dialog.value;
  if (!box || event.target !== box) return false;
  const { left, right, top, bottom } = box.getBoundingClientRect();
  return event.clientX < left || event.clientX > right || event.clientY < top || event.clientY > bottom;
}
function backdrop(event: MouseEvent) {
  if (startedOutside && outside(event)) dialog.value?.close();
  startedOutside = false;
}
async function closed() {
  const box = dialog.value;
  if (!box) return;
  await Promise.allSettled(box.getAnimations().map((effect) => effect.finished));
  if (dialog.value === box) emit('close');
}
</script>

<template>
  <dialog ref="dialog" @pointerdown="startedOutside = outside($event)" @click="backdrop" @close="closed">
    <button class="modal-close" type="button" :aria-label="words.WebClose" @click="dialog?.close()">
      <svg class="icon" viewBox="0 0 24 24" aria-hidden="true"><path d="m6 6 12 12m0-12L6 18" /></svg>
    </button>
    <slot />
  </dialog>
</template>

<style scoped>
dialog {
  max-height: 92dvh;
  overscroll-behavior: contain;
}
.modal-close {
  position: absolute;
  top: 18px;
  right: 15px;
  width: 44px;
  min-height: 44px;
  border-radius: 50%;
  padding: 0;
  background: transparent;
}
.modal-close .icon {
  color: var(--soft);
  width: 21px;
}
.modal-close:hover {
  background: var(--field);
}
.modal-close:hover .icon {
  color: var(--ink);
}
@media (max-width: 550px) {
  .modal-close {
    top: 10px;
    right: 6px;
  }
}
@media (prefers-reduced-motion: no-preference) {
  dialog[open]:not([data-enter='false']) {
    animation: modal-in 210ms var(--ease-out);
  }
  dialog[open]:not([data-enter='false'])::backdrop {
    animation: dim 170ms ease-out;
  }
  @keyframes modal-in {
    from {
      opacity: 0;
      transform: translateY(8px) scale(0.97);
    }
  }
  @keyframes dim {
    from {
      opacity: 0;
    }
  }
  @supports (transition-behavior: allow-discrete) and (overlay: auto) {
    dialog:not([open]),
    dialog:not([open])::backdrop {
      opacity: 0;
      transition:
        opacity 130ms ease-in,
        display 130ms allow-discrete,
        overlay 130ms allow-discrete;
    }
  }
}
</style>
