<script setup lang="ts">
import { onMounted, onUnmounted, ref, useTemplateRef, watchEffect } from 'vue';

import { clock, eyes, matrix } from '../eyeMatrix';

const props = defineProps<{
  grid: number;
  asleep: boolean;
  header: boolean;
  time: string | null;
  glyphs: string[];
  caption: boolean;
  dim: boolean;
}>();
const canvas = useTemplateRef<HTMLCanvasElement>('display');
const visible = ref(false);
const motion = matchMedia('(prefers-reduced-motion: reduce)');
const reduced = ref(motion.matches);
const update = () => {
  reduced.value = motion.matches;
};
const observer = new IntersectionObserver(([entry]) => {
  visible.value = entry.isIntersecting;
});
onMounted(() => {
  observer.observe(canvas.value!);
  motion.addEventListener('change', update);
});
onUnmounted(() => {
  observer.disconnect();
  motion.removeEventListener('change', update);
});
const start = performance.now();
let surface: ReturnType<typeof matrix> | undefined;
let size = 0;
watchEffect((cleanup) => {
  if (!canvas.value || !visible.value) return;
  const { grid, asleep, header, time } = props;
  if (!surface || grid !== size) {
    surface = matrix(canvas.value, grid);
    size = grid;
  }
  const { light, paint } = surface;
  const animate = !reduced.value;
  if (time) {
    light.fill(0);
    clock(light, grid, time, props.glyphs, props.caption, animate && props.dim);
    paint(performance.now(), false);
    return;
  }
  let frame = 0,
    last = -Infinity;
  function draw(now: number) {
    if (now - last >= 1000 / 30 - 1) {
      light.fill(0);
      eyes(light, grid, animate ? (now - start) / 1000 : 0, header, asleep);
      paint(now, animate && last !== -Infinity);
      last = now;
    }
    if (animate) frame = requestAnimationFrame(draw);
  }
  draw(performance.now());
  cleanup(() => cancelAnimationFrame(frame));
});
</script>
<template>
  <canvas :class="{ digits: !!time }" ref="display" width="720" height="720" aria-hidden="true" />
</template>
<style scoped>
@media (prefers-reduced-motion: no-preference) {
  .digits {
    animation: appear 360ms ease-out;
  }
  @keyframes appear {
    from {
      opacity: 0;
    }
  }
}
</style>
