<script setup lang="ts">
import { request } from '../api';
import { useStation } from '../station';
import PasswordField from './PasswordField.vue';

defineProps<{ icon: string }>();
const { words, stopped, busy, operation, perform, initial, preview, note, noteClass, load } = useStation();

function login(event: Event) {
  const data = Object.fromEntries(new FormData(event.target as HTMLFormElement));
  return perform(
    'login',
    async () => {
      noteClass.value = '';
      note.value = initial.value && !preview ? 'WebApproveHint' : 'MqttChecking';
      await request('login', data);
      await load();
    },
    (e) => {
      const errors: Record<string, string> = {
        401: 'WebBadLogin',
        403: 'WebDenied',
        429: 'WebTooMany',
        503: 'WebBusy',
      };
      note.value = errors[String(e)] ?? 'WebError';
      noteClass.value = 'error';
    },
  );
}
</script>
<template>
  <section id="welcome">
    <h1>
      <img alt="" :src="icon" width="46" height="46" />
      Local Air
    </h1>
    <p>{{ words.Settings }}</p>
    <p v-show="stopped" role="status">{{ words.WebStopped }}</p>
    <form id="login" v-show="!stopped" @submit.prevent="login">
      <label>
        <span>{{ words.MqttUsername }}</span>
        <input
          name="username"
          required
          autocomplete="username"
          spellcheck="false"
          autocapitalize="none"
          value="root"
        />
      </label>
      <label>
        <span>{{ words.Password }}</span>
        <PasswordField name="password" required autocomplete="current-password" maxlength="128" />
      </label>
      <button type="submit" class="primary" :disabled="busy" :aria-busy="operation === 'login'">
        {{ words.WebSignIn }}
      </button>
      <p v-show="note" id="loginNote" :class="noteClass" role="status">{{ words[note] }}</p>
    </form>
  </section>
</template>

<style scoped>
#welcome {
  max-width: 378px;
  margin: 0 auto;
  text-align: center;
  padding-top: max(36px, calc(46svh - 208px));
}
h1 {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 12px;
  font-size: 2rem;
  font-weight: 600;
  letter-spacing: -0.03em;
  margin: 14px 0 2px;
}
#welcome > p {
  font-size: 1.09rem;
  color: var(--soft);
}
#login {
  --input-bg: var(--row);
  --input-height: 54px;
  margin-top: 32px;
  text-align: left;
  display: grid;
  gap: 20px;
}
#login .primary {
  min-height: 54px;
  margin-top: 5px;
  font-size: 1.08rem;
}

#loginNote {
  text-align: center;
  color: var(--soft);
  font-size: 0.94rem;
  min-height: 46px;
}
</style>
