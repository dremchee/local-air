<script setup lang="ts">
import { useStation } from '../station';

const { words, info, busy, operation, run } = useStation();
</script>

<template>
  <section class="update" aria-labelledby="update-title">
    <h2 id="update-title">{{ words.SystemUpdate }}</h2>
    <div class="release">
      <div class="version">
        <svg class="icon" viewBox="0 0 24 24" aria-hidden="true">
          <path d="M12 16V4m-5 5 5-5 5 5M4 15v3a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-3" />
        </svg>
        <div>
          <strong>Local Air v{{ info.panelVersion }}</strong>
          <p>{{ info.trial ? words.TrialDisplay : words.BaseDisplay }}</p>
        </div>
      </div>
      <p v-if="info.versions" class="builds">
        <span>air-display {{ info.versions[1] }}</span>
        <span>local-air {{ info.versions[0] }}</span>
      </p>
      <p>{{ words.WebUpdateUnavailable }}</p>
      <div class="verify">
        <button
          v-if="info.canCheck || info.checking"
          class="subtle"
          type="button"
          :aria-busy="operation === 'verify' || info.checking"
          :disabled="busy || !info.canCheck"
          @click="run('verify', {})"
        >
          {{ words.CheckFiles }}
        </button>
        <p role="status" v-show="info.check !== words.CheckFiles">{{ info.check }}</p>
      </div>
    </div>
  </section>
</template>

<style scoped>
.update {
  margin-bottom: 28px;
}
.release {
  display: grid;
  gap: 16px;
  padding: clamp(16px, 3vw, 24px);
  border-radius: 20px;
  background: var(--row);
}
.version,
.verify,
.builds {
  display: flex;
  align-items: center;
  gap: 10px 16px;
}
.version .icon {
  padding: 11px;
  width: 46px;
  height: 46px;
  background: #293567;
  color: #b6c7ff;
  border-radius: 14px;
}
strong {
  font-size: 1.15rem;
  font-weight: 570;
}
.version p,
.builds,
.verify {
  color: var(--soft);
  font-size: 0.94rem;
}
.builds,
.verify {
  flex-wrap: wrap;
}
.verify {
  border-top: 1px solid var(--border);
  padding-top: 15px;
}
</style>
