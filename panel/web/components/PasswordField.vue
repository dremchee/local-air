<script setup lang="ts">
import { shallowRef, watch } from 'vue';

import { useStation } from '../station';

defineOptions({ inheritAttrs: false });
const { words } = useStation();
const value = defineModel<string>();
const visible = shallowRef(false);
watch(value, (next) => {
  if (!next) visible.value = false;
});
</script>
<template>
  <span class="password">
    <input v-bind="$attrs" v-model="value" :type="visible ? 'text' : 'password'" />
    <button
      type="button"
      :aria-pressed="visible"
      :aria-label="visible ? words.HidePassword : words.ShowPassword"
      @click="visible = !visible"
    >
      <svg class="icon" aria-hidden="true"><use :href="visible ? '#eye-off' : '#eye'" /></svg>
    </button>
  </span>
</template>
<style scoped>
.password {
  display: block;
  position: relative;
}
.password input {
  padding-right: 52px;
}
.password button {
  position: absolute;
  inset: 0 1px 0 auto;
  background: none;
  width: 46px;
  padding: 0;
}
.password button:focus-visible {
  outline: none;
}
.password .icon {
  width: 34px;
  height: 34px;
  padding: 6px;
  border-radius: 50%;
  color: var(--soft);
}
.password button:focus-visible .icon {
  outline: 2px solid var(--focus);
  outline-offset: 1px;
}
</style>
