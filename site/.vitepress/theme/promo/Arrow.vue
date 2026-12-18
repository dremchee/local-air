<script setup lang="ts">
defineProps<{ down?: boolean }>()
</script>

<template>
  <svg class="air-arrow" aria-hidden="true" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.25">
    <path :transform="down ? 'translate(0 16) scale(1 -1)' : undefined" d="M2 14 14 2M3 2h11v11" />
  </svg>
</template>
