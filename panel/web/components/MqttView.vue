<script setup lang="ts">
import { computed, ref, watch, onDeactivated } from 'vue';

import { changed } from '../api';
import { useStation } from '../station';
import type { Mqtt } from '../types';
import DataLoader from './DataLoader.vue';
import ModalDialog from './ModalDialog.vue';
import PasswordField from './PasswordField.vue';
import SaveActions from './SaveActions.vue';

const { info, busy, words, operation, saved, health, feed, save, run, fieldError, clearValidation } =
  useStation();
const confirming = ref(false);
function validate(b: Mqtt & { password: string | null }) {
  const octets = b.host.split('.').map(Number);
  const [a, c] = octets;
  if (
    octets.length !== 4 ||
    octets.some((n) => !Number.isInteger(n) || n < 0 || n > 255) ||
    octets.join('.') !== b.host ||
    !(a === 10 || a === 127 || (a === 192 && c === 168) || (a === 172 && c >= 16 && c <= 31))
  )
    return 'MqttPrivateIp';
  if (b.suffix.startsWith('sim_')) return 'MqttReservedId';
  if (b.password !== null && Boolean(b.username) !== Boolean(b.password)) return 'MqttInvalidAuth';
}

function draft() {
  const defaults: Mqtt = {
    revision: '',
    enabled: false,
    host: '',
    port: 1883,
    suffix: '',
    format: 'local_air',
    discovery: false,
    username: '',
    has_password: false,
  };
  return { ...(saved.value.mqtt ?? defaults), password: '' };
}
const mqtt = ref(draft());
function undo() {
  mqtt.value = draft();
  clearValidation();
}
watch(() => saved.value.mqtt, undo);
const native = computed(() => mqtt.value.format === 'local_air');
const client = computed(() => words.value.MqttId + ' · local_air_' + mqtt.value.suffix);
const destination = computed(() => {
  const b = mqtt.value;
  return (
    b.host +
    ':' +
    b.port +
    ' · ' +
    (native.value ? words.value.MqttLocal : 'Qingping') +
    (native.value && b.discovery ? ' + HA Discovery' : '')
  );
});
const formatHint = computed(() =>
  native.value
    ? 'local-air/device/local_air_' + mqtt.value.suffix + '/…'
    : 'qingping/<MAC>/up · sensorData. ' + words.value.MqttDiscoveryOff,
);
const keepPassword = computed(() => {
  const old = saved.value.mqtt;
  const b = mqtt.value;
  return (
    old?.has_password &&
    !b.password &&
    old.username === b.username &&
    old.host === b.host &&
    old.port === b.port
  );
});
const passwordHint = computed(() => (keepPassword.value ? words.value.PasswordSaved : ''));
const authHint = computed(() =>
  keepPassword.value
    ? words.value.MqttKeepPassword
    : mqtt.value.username
      ? words.value.MqttPasswordRequired
      : words.value.MqttAnonymousHint,
);
const mqttLocked = computed(() => busy.value || !saved.value.mqtt || health.value?.source === 'cli');
const mqttDirty = computed(() => !mqttLocked.value && changed(mqtt.value, draft()));
const status = computed(() => {
  const h = health.value;
  if (!h) return { label: words.value.MqttUnknown };
  if (h.source === 'cli') return { label: words.value.MqttManaged };
  if (h.error) return { label: words.value.MqttApplyError, state: 'offline' };
  if (h.pending || (!h.demo && h.revision !== saved.value.mqtt?.revision))
    return { label: words.value.MqttApplying, state: 'applying' };
  if (!saved.value.mqtt?.enabled) return { label: words.value.Disabled };
  return h.connected
    ? { label: words.value.MqttConnected, state: 'online' }
    : { label: words.value.MqttDisconnected, state: 'offline' };
});
function submitMqtt() {
  if (!mqttDirty.value) return;
  const error = validate({ ...mqtt.value, password: keepPassword.value ? null : mqtt.value.password });
  if (error) {
    fieldError.value = error;
    return;
  }
  if (!mqtt.value.enabled) return apply();
  confirming.value = true;
}
function cancel() {
  confirming.value = false;
}
onDeactivated(cancel);
function apply() {
  cancel();
  const { revision, enabled, host, port, suffix, format, discovery, username, password } = mqtt.value;
  return save('mqtt', {
    revision,
    enabled,
    host,
    port,
    suffix,
    format,
    discovery,
    username,
    password: keepPassword.value ? null : password,
  });
}
const canReport = computed(
  () =>
    saved.value.mqtt &&
    health.value?.report &&
    health.value.connected &&
    health.value.revision === saved.value.mqtt.revision,
);
const reportLabel = computed(() => info.value.report || words.value.MqttReport);
const report = () => run('report', { revision: saved.value.mqtt?.revision });
</script>
<template>
  <form @input="clearValidation" id="mqtt" v-if="saved.mqtt" @submit.prevent="submitMqtt">
    <div class="heading">
      <h2>{{ words.LocalMqtt }}</h2>
      <DataLoader v-if="!feed" compact />
      <span v-else id="status" :data-state="status.state" role="status">
        <DataLoader v-if="status.state === 'applying'" compact />
        {{ status.label }}
      </span>
    </div>
    <button
      type="button"
      id="report"
      v-show="canReport"
      :disabled="mqttDirty || busy || info.sending"
      :aria-busy="operation === 'report' || info.sending"
      @click="report"
    >
      {{ reportLabel }}
    </button>
    <fieldset :disabled="mqttLocked">
      <label class="toggle">
        <span>{{ words.MqttPublish }}</span>
        <input name="enabled" v-model="mqtt.enabled" type="checkbox" role="switch" />
      </label>
      <div class="pair">
        <label>
          <span>{{ words.MqttBroker }}</span>
          <input
            name="host"
            :aria-invalid="fieldError === 'MqttPrivateIp'"
            aria-describedby="hostError"
            v-model="mqtt.host"
            inputmode="url"
            autocapitalize="none"
            required
            maxlength="15"
            spellcheck="false"
          />
          <span id="hostError" class="error" role="alert" v-show="fieldError === 'MqttPrivateIp'">
            {{ words.MqttPrivateIp }}
          </span>
        </label>
        <label>
          <span>{{ words.MqttPort }}</span>
          <input
            name="port"
            v-model.number="mqtt.port"
            inputmode="numeric"
            required
            type="number"
            min="1"
            max="65535"
          />
        </label>
      </div>
      <label>
        <span>{{ words.MqttSuffix }}</span>
        <input
          name="suffix"
          :aria-invalid="fieldError === 'MqttReservedId'"
          aria-describedby="client suffixError"
          v-model="mqtt.suffix"
          required
          maxlength="24"
          pattern="[a-z0-9_]{1,24}"
          spellcheck="false"
          autocapitalize="none"
        />
        <span id="suffixError" class="error" role="alert" v-show="fieldError === 'MqttReservedId'">
          {{ words.MqttReservedId }}
        </span>
      </label>
      <p id="client" class="hint">{{ client }}</p>
    </fieldset>
    <h3>{{ words.MqttAuth }}</h3>
    <fieldset :disabled="mqttLocked">
      <div class="pair equal">
        <label>
          <span>{{ words.MqttUsername }}</span>
          <input
            name="username"
            :aria-invalid="fieldError === 'MqttInvalidAuth'"
            aria-describedby="authHint"
            v-model="mqtt.username"
            autocomplete="off"
            autocapitalize="none"
            spellcheck="false"
            maxlength="64"
          />
        </label>
        <label>
          <span>{{ words.Password }}</span>
          <PasswordField
            name="password"
            :aria-invalid="fieldError === 'MqttInvalidAuth'"
            aria-describedby="authHint"
            v-model="mqtt.password"
            autocomplete="new-password"
            maxlength="128"
            :placeholder="passwordHint"
          />
        </label>
      </div>
      <p class="hint" id="authHint" role="status" :class="fieldError === 'MqttInvalidAuth' ? 'error' : ''">
        {{ fieldError === 'MqttInvalidAuth' ? words.MqttInvalidAuth : authHint }}
      </p>
    </fieldset>
    <h3>{{ words.MqttFormat }}</h3>
    <fieldset :disabled="mqttLocked">
      <div class="segments" :data-format="mqtt.format" role="radiogroup" :aria-label="words.MqttFormat">
        <label>
          <input name="format" v-model="mqtt.format" type="radio" value="local_air" />
          <span>{{ words.MqttLocal }}</span>
        </label>
        <label>
          <input name="format" v-model="mqtt.format" type="radio" value="qingping" />
          Qingping
        </label>
      </div>
      <label class="toggle" id="discovery" v-show="native">
        Home Assistant Discovery
        <input name="discovery" v-model="mqtt.discovery" type="checkbox" role="switch" />
      </label>
      <p id="formatHint" class="hint">{{ formatHint }}</p>
    </fieldset>
    <SaveActions :dirty="mqttDirty" @undo="undo" />
  </form>
  <ModalDialog v-if="confirming" id="confirm" aria-labelledby="mqtt-confirm-title" @close="cancel">
    <h3 id="mqtt-confirm-title">{{ words.MqttConfirm }}</h3>
    <p id="destination">{{ destination }}</p>
    <p>{{ words.MqttPlain }}</p>
    <form method="dialog" class="actions">
      <button id="cancel" type="submit">{{ words.Cancel }}</button>
      <button type="button" class="primary" id="apply" @click="apply">{{ words.Ok }}</button>
    </form>
  </ModalDialog>
</template>

<style scoped>
#status {
  display: flex;
  align-items: center;
  gap: 8px;
  color: var(--soft);
  font-size: 0.94rem;
}
#status:not([data-state='applying'])::before {
  content: '';
  height: 9px;
  width: 9px;
  background: currentColor;
  border-radius: 50%;
}
#status[data-state='online'] {
  color: var(--green);
}
#status[data-state='offline'] {
  color: var(--amber);
}
.segments {
  display: flex;
  position: relative;
  padding: 4px;
  background: var(--field);
  border-radius: 14px;
}
.segments::before {
  content: '';
  position: absolute;
  inset: 4px 50% 4px 4px;
  background: var(--accent);
  border-radius: 11px;
  transition: transform 230ms var(--ease-out);
}
.segments[data-format='qingping']::before {
  transform: translateX(100%);
}
.segments label {
  text-align: center;
  flex: 1;
  cursor: pointer;
  position: relative;
  padding: 10px;
  border-radius: 11px;
  font-size: 1rem;
}
.segments input {
  position: absolute;
  opacity: 0;
  inset: 0;
  margin: 0;
  cursor: pointer;
  width: 100%;
  height: 100%;
}
.segments label:has(:checked) {
  color: var(--on-accent);
}
.segments label:has(:focus-visible) {
  outline: 2px solid var(--focus);
  outline-offset: 2px;
}
dialog #destination {
  color: white;
}
dialog #cancel {
  background: var(--field);
}
.segments label:has(:disabled) {
  opacity: 0.67;
}
.segments input:disabled {
  cursor: not-allowed;
}
#report {
  margin-bottom: 16px;
}
@media (max-width: 550px) {
  #status {
    font-size: 0.82rem;
  }
}
</style>
