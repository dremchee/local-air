<script setup lang="ts">
import { computed } from 'vue';

import { request } from '../api';
import { useStation } from '../station';
import PasswordField from './PasswordField.vue';

const { words, busy, operation, perform, fieldError, clearValidation, ask, initial, signOut, failure } =
  useStation();
const minimum = 10;
const passwordLength = computed(() => words.value.WebPasswordLength.replace('{min}', String(minimum)));
function submitAccount(event: Event) {
  const { current, password, again } = Object.fromEntries(new FormData(event.target as HTMLFormElement));
  if (password !== again) {
    fieldError.value = 'PasswordMismatch';
    return;
  }
  if (password === current) {
    fieldError.value = 'PasswordUnchanged';
    return;
  }
  return perform(
    'password',
    async () => {
      await request('password', { current, password });
      initial.value = false;
      signOut('WebPasswordChanged');
    },
    (e) => {
      if (e === 403) fieldError.value = 'IncorrectPassword';
      else failure(e);
    },
  );
}
</script>
<template>
  <form @input="clearValidation" id="account" @submit.prevent="submitAccount">
    <h2>{{ words.WebAccess }}</h2>
    <fieldset>
      <label>
        <span>{{ words.MqttUsername }}</span>
        <input name="username" value="root" readonly autocomplete="username" />
      </label>
      <label>
        <span>{{ words.CurrentPassword }}</span>
        <PasswordField
          name="current"
          :aria-invalid="fieldError === 'IncorrectPassword'"
          aria-describedby="currentError"
          required
          maxlength="128"
          autocomplete="current-password"
        />
        <span id="currentError" class="error" role="alert" v-show="fieldError === 'IncorrectPassword'">
          {{ words.IncorrectPassword }}
        </span>
      </label>
      <label>
        <span>{{ words.NewPassword }}</span>
        <PasswordField
          name="password"
          :aria-invalid="fieldError === 'PasswordUnchanged'"
          aria-describedby="passwordError"
          required
          :minlength="minimum"
          maxlength="128"
          :placeholder="passwordLength"
          autocomplete="new-password"
        />
        <span id="passwordError" class="error" role="alert" v-show="fieldError === 'PasswordUnchanged'">
          {{ words.PasswordUnchanged }}
        </span>
      </label>
      <label>
        <span>{{ words.RepeatPassword }}</span>
        <PasswordField
          name="again"
          :aria-invalid="fieldError === 'PasswordMismatch'"
          aria-describedby="againError"
          required
          maxlength="128"
          autocomplete="new-password"
        />
        <span id="againError" class="error" role="alert" v-show="fieldError === 'PasswordMismatch'">
          {{ words.PasswordMismatch }}
        </span>
      </label>
      <p class="hint">{{ words.WebPasswordEffect }}</p>
    </fieldset>
    <div class="actions">
      <button type="submit" class="primary" :disabled="busy" :aria-busy="operation === 'password'">
        {{ words.ChangePassword }}
      </button>
    </div>
    <details>
      <summary>{{ words.WebStart }}</summary>
      <p>{{ words.WebStopHint }}</p>
      <button
        type="button"
        class="danger"
        @click="ask('stop')"
        :disabled="busy"
        :aria-busy="operation === 'stop'"
      >
        {{ words.WebStop }}
      </button>
    </details>
  </form>
</template>
