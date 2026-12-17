import { request } from './api.mjs';
import { registerComponents } from './component.mjs';
import { account } from './components/account/account.mjs';
import { dialogs } from './components/dialogs/dialogs.mjs';
import { display, displayDraft } from './components/display/display.mjs';
import { place } from './components/location/location.mjs';
import { login } from './components/login/login.mjs';
import { mqtt } from './components/mqtt/mqtt.mjs';
import { PasswordField, resetSecrets } from './components/password/password.mjs';
import { regional, regionalDraft } from './components/regional/regional.mjs';
import { sensorDraft, sensors } from './components/sensors/sensors.mjs';
import { system } from './components/system/system.mjs';
import { createToast } from './components/toast/toast.mjs';
import { wifi } from './components/wifi/wifi.mjs';
import { language, locationOptions, options, updateLanguage } from './locale.mjs';
import { createUpdates } from './updates.mjs';

registerComponents({ 'cgs-password': PasswordField });

for (const name of ['saver_min', 'adapter_min', 'battery_min']) {
  for (const n of name === 'saver_min' ? language.saverDelays : language.offDelays) {
    document.getElementById('display').elements.namedItem(name).add(new Option('', n));
  }
}
updateLanguage(language);
// Each section has its own address, so Back, reload and links keep it.
const TABS = ['mqtt', 'display', 'sensors', 'regional', 'location', 'wifi', 'system', 'account'];
const tabFromUrl = () => {
  const name = window.location.hash.slice(1);
  return TABS.includes(name) ? name : null;
};
const emptyInfo = () => ({ networks: [], about: [], samples: [] });

// Keep one reactive state for unsaved changes across sections. Copy property
// descriptors so derived values are evaluated by Alpine, not at module import.
function station() {
  const updates = createUpdates();
  const state = {
    words: language.words,
    preview: location.hostname === '127.0.0.1',
    stopped: false,
    signedIn: null,
    initial: false,
    operation: '',
    get busy() {
      return this.operation !== '';
    },
    diagnostics: false,
    tab: tabFromUrl() || 'mqtt',
    note: 'MqttChecking',
    noteClass: '',
    toast: createToast(),
    fieldError: '',
    clearValidation() {
      this.fieldError = '';
    },
    info: emptyInfo(),
    sensors: { offsets: [] },
    regional: {},
    weather: {},
    manualTime: '',
    timeServers: '',
    second: false,
    wifi: {},
    wifiEditor: false,
    action: '',
    pendingWifi: null,
    saved: {},
    mqtt: {},
    display: { units: {} },
    health: null,
    async init() {
      try {
        const session = await request('session');
        this.initial = session.initial;
        if (session.signed_in) await this.load();
        else {
          this.note = this.preview ? 'WebPreviewLogin' : this.initial ? 'WebFirstHint' : '';
          this.signedIn = false;
        }
      } catch (e) {
        this.note = e === 401 ? 'WebSignInAgain' : 'WebError';
        this.noteClass = 'error';
        this.signedIn = false;
      }
      window.addEventListener('popstate', () => {
        const name = tabFromUrl() || 'mqtt';
        if (name !== this.tab) this.selectTab(name, false, false);
      });
      document.addEventListener('visibilitychange', () => updates.start(this));
      window.addEventListener('pagehide', updates.stop);
      window.addEventListener('pageshow', (event) => {
        if (event.persisted) updates.start(this);
      });
    },
    get showLogin() {
      // null while restoring the session and fetching the initial settings.
      return this.signedIn === false;
    },
    reloadAction() {
      return { action: 'WebReload', onAction: () => this.ask('reload') };
    },
    failure(code, retry) {
      if (code === 401) return this.signOut('WebSignInAgain');
      const text =
        {
          403: 'IncorrectPassword',
          409: 'WebConflict',
          422: 'WebCheckFields',
          429: 'WebTooMany',
          500: 'SaveError',
          503: 'WebBusy',
        }[code] || 'WebError';
      this.toast.error(text, [409, 500].includes(code) ? this.reloadAction() : retry);
    },
    signOut(text) {
      updates.stop();
      this.toast.clear();
      this.clearValidation();
      this.signedIn = false;
      this.health = null;
      this.saved = {};
      locationOptions();
      this.mqtt = {};
      this.display = { units: {} };
      resetSecrets();
      this.info = emptyInfo();
      this.sensors = { offsets: [] };
      this.regional = {};
      this.weather = {};
      this.manualTime = '';
      this.wifi = {};
      this.wifiEditor = false;
      this.wifiPage = 1;
      this.cancelAction();
      this.$refs.confirm.close();
      this.noteClass = '';
      this.note = text;
    },
    async logout() {
      if (this.busy) return;
      this.operation = 'logout';
      try {
        await request('logout', {});
        this.signOut('WebSignedOut');
      } catch (e) {
        this.failure(e);
      } finally {
        this.operation = '';
      }
    },
    async reload() {
      if (this.busy) return;
      this.operation = 'reload';
      try {
        await this.load();
      } catch (e) {
        this.failure(e);
      } finally {
        this.operation = '';
      }
    },
    async load() {
      this.saved = await request('settings');
      this.toast.clear();
      this.clearValidation();
      resetSecrets();
      this.backToNetworks();
      this.mqtt = { ...this.saved.mqtt, password: '' };
      this.info = this.saved.info;
      options('language', this.info.languages);
      this.display = displayDraft(this.saved.display);
      locationOptions(this.saved.regional);
      this.regional = regionalDraft(this.saved.regional);
      this.resetWeather();
      this.resetTime();
      this.sensors = sensorDraft(this.saved.sensors);
      this.manualTime = '';
      this.second = false;
      this.signedIn = true;
      this.selectTab(this.tab, true);
      await this.syncLocale(this.info.locale).catch((e) => this.failure(e));
    },
    async syncLocale(locale) {
      if (!locale || locale === language.locale) return;
      const next = await request('locale');
      updateLanguage(next, this.saved.regional);
      this.words = next.words;
      if (this.saved.regional && this.regional.locale === this.saved.regional.locale) {
        this.regional.locale = next.locale;
        this.saved.regional.locale = next.locale;
      }
    },
    toggleDiagnostics(event) {
      this.diagnostics = event.target.open;
      if (this.tab === 'system') updates.start(this, true);
    },
    changeTab(event) {
      this.selectTab(event.target.value);
    },
    selectTab(name, fresh = false, remember = true) {
      const url = `#${name}`;
      if (remember && window.location.hash !== url) {
        // The first selection replaces the entry, so Back leaves the page.
        if (fresh) history.replaceState(null, '', url);
        else history.pushState(null, '', url);
      }
      if (this.wifiEditor && name !== 'wifi') this.backToNetworks();
      if (this.tab === 'location' && name !== 'location') this.clearWeatherSecrets();
      this.tab = name;
      this.clearValidation();
      updates.start(this, fresh);
      if (name === 'mqtt' && !this.saved.mqtt) this.toast.error('MqttUnavailable', this.reloadAction());
    },
    undo() {
      if (this.tab === 'mqtt') this.mqtt = { ...this.saved.mqtt, password: '' };
      else if (this.tab === 'display') this.display = displayDraft(this.saved.display);
      else if (this.tab === 'sensors') this.sensors = sensorDraft(this.saved.sensors);
      else if (this.tab === 'location') this.regional.location = regionalDraft(this.saved.regional).location;
      else if (this.tab === 'regional') {
        locationOptions(this.saved.regional);
        this.regional = regionalDraft(this.saved.regional);
        this.manualTime = '';
        this.second = false;
      }
      this.clearValidation();
    },
    async run(name, payload) {
      if (this.busy) return;
      this.operation = name;
      try {
        const result = await request(name, payload);
        if (name === 'stop') {
          this.stopped = true;
          this.signOut('WebStopped');
          return;
        }
        if (name === 'reset') {
          await this.load();
          this.toast.success('SettingsSaved');
        } else {
          this.info = result;
          updates.schedule(this);
        }
      } catch (e) {
        this.failure(e);
      } finally {
        this.operation = '';
      }
    },
    async save(key, payload) {
      if (this.busy) return;
      this.operation = 'save';
      try {
        const result = await request(key, payload);
        if (result.info) this.info = result.info;
        this.saved[key] = result[key];
        this.undo();
        if (result.synced === false) this.toast.warning('MqttSyncPending', this.reloadAction());
        else if (result.review) this.toast.info('WebDeviceConfirm');
        else this.toast.success('SettingsSaved');
        if (result.info) await this.syncLocale(result.info.locale);
      } catch (e) {
        this.failure(e);
      } finally {
        this.operation = '';
      }
    },
    get dirty() {
      return {
        mqtt: this.mqttDirty,
        display: this.displayDirty,
        sensors: this.sensorsDirty,
        regional: this.regionalDirty,
        location: this.locationDirty,
      }[this.tab];
    },
  };
  for (const section of [login, mqtt, display, sensors, regional, place, wifi, system, account, dialogs]) {
    Object.defineProperties(state, Object.getOwnPropertyDescriptors(section));
  }
  return state;
}

document.addEventListener('alpine:init', () => window.Alpine.data('station', station), { once: true });
// The bundled CSP build starts itself. Register elements and state first.
// biome-ignore lint/correctness/noUnresolvedImports: Rust serves the bundled CSP build at this URL.
await import('/alpine.js');
