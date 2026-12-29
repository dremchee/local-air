<script setup lang="ts">
import { Wifi, ChevronRight } from '@lucide/vue';
import { computed, ref, shallowRef, nextTick, onDeactivated, useTemplateRef } from 'vue';

import { useStation } from '../station';
import type { Network } from '../types';
import PasswordField from './PasswordField.vue';

const { info, busy, words, operation, confirmation, run } = useStation();
const networkBack = useTemplateRef<HTMLButtonElement>('networkBack');
const pageSize = 8;
const wifiPage = shallowRef(1);
const nearbyNetworks = computed(() => info.value.networks.filter((n) => !n.away));
const awayNetworks = computed(() => info.value.networks.filter((n) => n.away));
const wifiPages = computed(() => Math.max(1, Math.ceil(nearbyNetworks.value.length / pageSize)));
const currentWifiPage = computed(() => Math.min(wifiPage.value, wifiPages.value));
const wifiNetworks = computed(() =>
  nearbyNetworks.value.slice((currentWifiPage.value - 1) * pageSize, currentWifiPage.value * pageSize),
);
const wifiPageLabel = computed(() => currentWifiPage.value + ' / ' + wifiPages.value);
function previousNetworks() {
  wifiPage.value = Math.max(1, currentWifiPage.value - 1);
}
function nextNetworks() {
  wifiPage.value = Math.min(wifiPages.value, currentWifiPage.value + 1);
}
const wifiEditor = shallowRef(false);
const editing = shallowRef(false);
const blank = () => ({
  ssid: '',
  label: '',
  security: 'Wpa2',
  saved: false,
  hidden: true,
  away: false,
  password: '',
});
const wifi = ref(blank());
function backToNetworks() {
  wifiEditor.value = false;
  wifi.value = blank();
}
onDeactivated(backToNetworks);
const wifiLocked = computed(() => busy.value || info.value.wifiBusy);
const secured = computed(() => wifi.value.security !== 'Open');
const needsPassword = computed(() => secured.value && !wifi.value.saved);
const wifiPlaceholder = computed(() => (wifi.value.saved ? words.value.PasswordSaved : ''));
const networkLabel = (n: Network) => (n.connected ? words.value.WifiConnected + ' · ' : '') + n.label;
function scan() {
  wifiPage.value = 1;
  return run('wifi', { action: 'scan' });
}
function chooseWifi({
  ssid,
  label,
  security,
  saved,
  away,
}: Pick<Network, 'label' | 'ssid' | 'security' | 'saved' | 'away'>) {
  wifi.value = { ssid, label, security, saved, away, hidden: !ssid, password: '' };
  editing.value = !ssid;
  wifiEditor.value = true;
  void nextTick(() => networkBack.value?.focus());
}
function editNetwork() {
  // An edited name or security type must never reuse credentials for the scanned SSID.
  wifi.value.hidden = true;
  wifi.value.saved = false;
  wifi.value.password = '';
  editing.value = true;
}
function otherWifi() {
  chooseWifi(blank());
}
function confirmNetwork(kind: 'join' | 'forget', payload: unknown) {
  confirmation.value = {
    kind,
    ssid: wifi.value.ssid,
    confirm: () => {
      backToNetworks();
      return run('wifi', payload);
    },
  };
}
function joinWifi() {
  const { hidden, ssid, password, security, saved } = wifi.value;
  confirmNetwork(
    'join',
    saved && !password
      ? { action: 'saved', ssid }
      : { action: 'connect', hidden, ssid, security, password: secured.value ? password : '' },
  );
}
function forgetWifi() {
  confirmNetwork('forget', { action: 'forget', ssid: wifi.value.ssid });
}
</script>
<template>
  <section id="wifi">
    <div class="heading">
      <h2>Wi-Fi</h2>
      <button type="button" ref="networkBack" v-show="wifiEditor" @click="backToNetworks">
        {{ words.Back }}
      </button>
      <button
        type="button"
        v-show="!wifiEditor"
        @click="scan"
        :disabled="wifiLocked"
        :aria-busy="operation === 'wifi' || info.wifiBusy"
      >
        {{ words.WifiScan }}
      </button>
    </div>
    <p class="error" role="status" v-show="info.wifiError">{{ info.wifiError }}</p>
    <fieldset v-show="!wifiEditor" :disabled="wifiLocked">
      <div class="pager" v-show="wifiPages > 1">
        <button type="button" @click="previousNetworks" :disabled="currentWifiPage === 1">
          {{ words.Back }}
        </button>
        <span aria-live="polite">{{ wifiPageLabel }}</span>
        <button type="button" @click="nextNetworks" :disabled="currentWifiPage === wifiPages">
          {{ words.Next }}
        </button>
      </div>
      <template v-for="network in wifiNetworks" :key="network.ssid">
        <button
          type="button"
          class="network"
          @click="chooseWifi(network)"
          :disabled="info.readOnly || !network.supported"
        >
          <Wifi :size="21" aria-hidden="true" />
          <span>{{ network.ssid }}</span>
          <small :class="{ connected: network.connected }">{{ networkLabel(network) }}</small>
          <ChevronRight :size="18" />
        </button>
      </template>
      <button type="button" class="subtle" @click="otherWifi" :disabled="info.readOnly">
        {{ words.OtherNetwork }}
      </button>
      <h3 v-show="awayNetworks.length">{{ words.SavedNetworks }}</h3>
      <template v-for="network in awayNetworks" :key="network.ssid">
        <button type="button" class="network" @click="chooseWifi(network)" :disabled="info.readOnly">
          <Wifi :size="21" aria-hidden="true" />
          <span>{{ network.ssid }}</span>
          <small>{{ network.label }}</small>
        </button>
      </template>
    </fieldset>
    <form v-if="wifiEditor" @submit.prevent="joinWifi">
      <fieldset :disabled="wifiLocked">
        <div v-if="!editing" class="network focus">
          <Wifi :size="24" aria-hidden="true" />
          <span>
            {{ wifi.ssid }}
            <small>{{ wifi.label }}</small>
          </span>
          <button v-if="!wifi.away" type="button" class="undo" @click="editNetwork">
            {{ words.WebEdit }}
          </button>
        </div>
        <template v-else>
          <label>
            <span>{{ words.NetworkName }}</span>
            <input
              :aria-label="words.NetworkName"
              autocomplete="off"
              autocapitalize="none"
              spellcheck="false"
              required
              maxlength="32"
              v-model="wifi.ssid"
            />
          </label>
          <label>
            <span>{{ words.Security }}</span>
            <select v-model="wifi.security">
              <option value="Wpa2">WPA2/WPA3</option>
              <option value="Wpa">WPA</option>
              <option value="Open">{{ words.NoSecurity }}</option>
            </select>
          </label>
        </template>
        <label v-show="secured && !wifi.away">
          <span>{{ words.Password }}</span>
          <PasswordField
            autocomplete="new-password"
            maxlength="64"
            :required="needsPassword"
            v-model="wifi.password"
            :placeholder="wifiPlaceholder"
          />
        </label>
        <p class="hint">{{ wifi.away ? words.NetworkOutOfRange : words.WifiSwitchHint }}</p>
      </fieldset>
      <div class="actions">
        <button type="button" class="forget" v-show="wifi.saved" :disabled="wifiLocked" @click="forgetWifi">
          {{ words.Forget }}
        </button>
        <button type="button" class="undo" :disabled="wifiLocked" @click="backToNetworks">
          {{ words.Cancel }}
        </button>
        <button type="submit" class="primary" v-show="!wifi.away" :disabled="wifiLocked">
          {{ words.Join }}
        </button>
      </div>
    </form>
  </section>
</template>

<style scoped>
.pager {
  display: flex;
  align-items: center;
  justify-content: space-between;
  color: var(--soft);
  font-variant-numeric: tabular-nums;
}
.pager button {
  background: var(--field);
  padding: 0 12px;
}
.network {
  background: transparent;
  color: var(--ink);
  font-weight: 500;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  text-align: left;
  overflow-wrap: anywhere;
  padding: 12px 0;
}
.network span {
  flex: 1;
}
.network svg {
  flex: none;
  color: var(--soft);
}
.network .connected {
  color: var(--green);
}
.network.focus {
  border-bottom: 1px solid var(--border);
  padding-bottom: 22px;
}
.network .undo,
.forget {
  background: transparent;
  border: 1px solid #ffffff30;
}
.network .undo:enabled:hover,
.forget:enabled:hover {
  background: #ffffff0b;
}
.focus small {
  display: block;
  margin-top: 3px;
}

@media (max-width: 550px) {
  button.network small {
    max-width: 45%;
  }
  .network .undo {
    padding: 0 12px;
  }
  .actions {
    flex-wrap: wrap;
  }
}
.network small {
  color: var(--soft);
}
</style>
