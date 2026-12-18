import {
  computed,
  inject,
  onMounted,
  onUnmounted,
  provide,
  reactive,
  ref,
  shallowRef,
  watch,
  watchEffect,
  type InjectionKey,
} from 'vue';
import { useRoute } from 'vue-router';

import { request } from './api';
import { createToast, type ToastAction } from './toast';
import type { Health, Language, Reading, Settings } from './types';
import { createUpdates } from './updates';

export type Confirmation = {
  kind: 'reload' | 'stop' | 'reset' | 'forget' | 'join';
  ssid?: string;
  confirm: () => void;
};
const stationKey: InjectionKey<ReturnType<typeof createStation>> = Symbol('station');
export function useStation() {
  const station = inject(stationKey);
  if (!station) throw new Error('Station provider missing');
  return station;
}
export function provideStation(language: Language) {
  const station = createStation(language);
  provide(stationKey, station);
  return station;
}
function createStation(initialLanguage: Language) {
  const updates = createUpdates();
  const language = shallowRef(initialLanguage);
  const words = computed(() => language.value.words);
  watchEffect(() => {
    document.documentElement.lang = language.value.locale;
    document.title = `Local Air · ${words.value.Settings}`;
  });
  const preview = location.hostname === '127.0.0.1';
  const stopped = shallowRef(false);
  const initial = shallowRef(false);
  const restoring = shallowRef(true);
  const note = shallowRef('');
  const noteClass = shallowRef('');
  const operation = shallowRef('');
  const busy = computed(() => !!operation.value);
  const route = useRoute();
  const tab = computed(() => String(route.name));
  const toast = createToast();
  const fieldError = shallowRef('');
  const confirmation = shallowRef<Confirmation>();
  const session = ref<Settings>();
  const revision = shallowRef(0);
  // Only mounted settings views consume saved data.
  const saved = computed(() => {
    if (!session.value) throw new Error('No active session');
    return session.value;
  });
  const info = computed(() => saved.value.info);
  const health = shallowRef<Health | null>(null);
  const readings = shallowRef<Reading[]>([]);
  const feed = shallowRef('');
  const diagnostics = shallowRef(false);
  const live = reactive({
    tab,
    signedIn: computed(() => !!session.value),
    busy,
    diagnostics,
    health,
    readings,
    feed,
    get info() {
      return saved.value.info;
    },
    set info(value) {
      saved.value.info = value;
    },
    syncLocale,
    failure,
  });
  const clearValidation = () => {
    fieldError.value = '';
  };
  function retryFeed() {
    updates.start(live, true);
  }
  function toggleDiagnostics(event: Event) {
    diagnostics.value = (event.target as HTMLDetailsElement).open;
    if (tab.value === 'system') retryFeed();
  }
  async function syncLocale(locale: string) {
    if (!locale || locale === language.value.locale) return;
    const current = session.value;
    const next = await request('locale');
    if (!current || current !== session.value) return;
    language.value = next;
    current.regional.locale = next.locale;
  }
  watch(tab, () => activate(false));
  function activate(fresh: boolean) {
    confirmation.value = undefined;
    clearValidation();
    updates.start(live, fresh);
    if (tab.value === 'mqtt' && session.value && !session.value.mqtt)
      toast.error('MqttUnavailable', reloadAction());
  }
  function signOut(message: string) {
    updates.stop();
    confirmation.value = undefined;
    session.value = undefined;
    diagnostics.value = false;
    health.value = null;
    readings.value = [];
    feed.value = '';
    toast.clear();
    clearValidation();
    noteClass.value = '';
    note.value = message;
  }
  function reloadAction(): ToastAction {
    return { action: 'WebReload', onAction: () => ask('reload') };
  }
  function failure(code: unknown, retry?: ToastAction) {
    if (code === 401) return signOut('WebSignInAgain');
    const messages: Record<string, string> = {
      403: 'IncorrectPassword',
      409: 'WebConflict',
      422: 'WebCheckFields',
      429: 'WebTooMany',
      500: 'SaveError',
      503: 'WebBusy',
    };
    toast.error(messages[String(code)] || 'WebError', code === 409 || code === 500 ? reloadAction() : retry);
  }
  async function load() {
    const data = await request('settings');
    toast.clear();
    session.value = data;
    revision.value++;
    diagnostics.value = false;
    activate(true);
    await syncLocale(data.info.locale).catch((e) => failure(e));
  }
  async function perform(name: string, task: () => Promise<void>, onError: (e: unknown) => void = failure) {
    if (busy.value) return;
    operation.value = name;
    try {
      await task();
    } catch (e) {
      onError(e);
    } finally {
      operation.value = '';
    }
  }
  function logout() {
    return perform('logout', async () => {
      await request('logout', {});
      signOut('WebSignedOut');
    });
  }
  function run(name: 'preview' | 'verify' | 'report' | 'wifi', payload: unknown) {
    return perform(name, async () => {
      const result = await request(name, payload);
      if (!session.value) return;
      session.value.info = result;
      updates.schedule(live);
    });
  }
  function ask(kind: 'reload' | 'stop' | 'reset') {
    confirmation.value = {
      kind,
      confirm: () =>
        perform(kind, async () => {
          if (kind === 'stop') {
            await request('stop', { confirm: true });
            stopped.value = true;
            signOut('WebStopped');
            return;
          }
          if (kind === 'reset') {
            const { display, sensors, regional } = saved.value;
            await request('reset', { confirm: true, display, sensors, regional });
          }
          await load();
          if (kind === 'reset') toast.success('SettingsSaved');
        }),
    };
  }
  function save(key: 'display' | 'sensors' | 'regional' | 'mqtt', payload: unknown) {
    return perform('save', async () => {
      const current = saved.value;
      const result = await request(key, payload);
      if (session.value !== current) return;
      if ('info' in result && result.info) current.info = result.info;
      if ('weather' in result && result.weather) current.weather = result.weather;
      if ('mqtt' in result) current.mqtt = result.mqtt;
      if ('display' in result) current.display = result.display;
      if ('regional' in result) current.regional = result.regional;
      if ('sensors' in result) current.sensors = result.sensors;
      clearValidation();
      if ('synced' in result && !result.synced) toast.warning('MqttSyncPending', reloadAction());
      else if ('review' in result && result.review) toast.info('WebDeviceConfirm');
      else toast.success('SettingsSaved');
      if ('info' in result && result.info) await syncLocale(result.info.locale);
    });
  }
  const metric = (index: number) =>
    ['PM2.5', 'tVOC', 'CO₂', words.value.Humidity, words.value.Temperature][index];
  const unit = (index: number) =>
    [words.value.Micrograms, 'ppb', 'ppm', words.value.PercentagePoints, '°C'][index];
  function resume() {
    updates.start(live);
  }
  function show(event: PageTransitionEvent) {
    if (event.persisted) resume();
  }
  onMounted(async () => {
    document.addEventListener('visibilitychange', resume);
    window.addEventListener('pagehide', updates.stop);
    window.addEventListener('pageshow', show);
    try {
      const result = await request('session');
      initial.value = result.initial;
      if (result.signed_in) await load();
      else note.value = initial.value && !preview ? 'WebFirstHint' : '';
    } catch (e) {
      note.value = e === 401 ? 'WebSignInAgain' : 'WebError';
      noteClass.value = 'error';
    } finally {
      restoring.value = false;
    }
  });
  onUnmounted(() => {
    updates.stop();
    toast.clear();
    document.removeEventListener('visibilitychange', resume);
    window.removeEventListener('pagehide', updates.stop);
    window.removeEventListener('pageshow', show);
  });
  return {
    language,
    words,
    preview,
    initial,
    stopped,
    note,
    noteClass,
    restoring,
    session,
    revision,
    saved,
    info,
    operation,
    busy,
    tab,
    toast,
    fieldError,
    clearValidation,
    confirmation,
    health,
    readings,
    feed,
    retryFeed,
    toggleDiagnostics,
    signOut,
    logout,
    failure,
    reloadAction,
    load,
    perform,
    run,
    ask,
    save,
    metric,
    unit,
  };
}
