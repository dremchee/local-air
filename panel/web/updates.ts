import { request, received } from './api';
import type { ToastAction } from './toast';
import type { Responses, Info, Reading, Health } from './types';
interface LiveView {
  tab: string;
  signedIn: boolean;
  info: Info;
  busy: boolean;
  diagnostics: boolean;
  readings: Reading[];
  health: Health | null;
  feed: string;
  syncLocale: (locale: string) => Promise<void>;
  failure: (e: unknown, retry?: ToastAction) => void;
}

// Only a live view owns a stream. Fall back to one lightweight GET at a time
// when the panel's stream slots are full or the connection is interrupted.
function subscribe<K extends 'samples' | 'status'>(
  path: K,
  receive: (data: Responses[K]) => void,
  failure: (error?: unknown) => void,
) {
  let source: EventSource | null = null;
  let timeout: ReturnType<typeof setTimeout> | undefined;
  let stopped = false;
  let hasSample = false;
  function close() {
    clearTimeout(timeout);
    source?.close();
    source = null;
  }
  async function fallback() {
    if (stopped) return;
    if (source && hasSample) failure();
    close();
    try {
      const value = await request(path);
      if (!stopped) receive(value);
    } catch (e) {
      if (!stopped) failure(e);
    }
    if (!stopped) timeout = setTimeout(fallback, 15000);
  }
  function heartbeat() {
    clearTimeout(timeout);
    timeout = setTimeout(fallback, 35000);
  }
  if (window.EventSource) {
    source = new EventSource(`/api/events/${path}`);
    source.onmessage = (event) => {
      if (!source) return;
      heartbeat();
      try {
        received();
        receive(JSON.parse(event.data));
        hasSample = true;
      } catch {
        fallback();
      }
    };
    source.addEventListener('ping', () => {
      if (source) {
        received();
        heartbeat();
      }
    });
    source.onerror = () => {
      if (source) fallback();
    };
    timeout = setTimeout(fallback, 8000);
  } else fallback();
  return () => {
    stopped = true;
    close();
  };
}

export function createUpdates() {
  let unsubscribe: (() => void) | null = null;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let version = 0;
  function stop() {
    version++;
    clearTimeout(timer);
    unsubscribe?.();
    unsubscribe = null;
  }
  function schedule(app: LiveView) {
    clearTimeout(timer);
    if (!app.signedIn || document.hidden) return;
    const { tab, info } = app;
    const pending =
      (tab === 'wifi' && info.wifiBusy) ||
      (tab === 'system' && info.checking) ||
      (tab === 'mqtt' && (info.sending || info.report));
    // The gallery interpolates seconds locally between device clock updates.
    const delay = pending ? 1000 : ['regional', 'screen', 'overview'].includes(tab) ? 60000 : 0;
    if (delay) timer = setTimeout(() => readInfo(app), delay);
  }
  async function readInfo(app: LiveView) {
    const current = version;
    if (!app.signedIn || document.hidden) return;
    if (app.busy) return schedule(app);
    try {
      const info = await request('info');
      if (current !== version) return;
      if (app.busy) return schedule(app);
      app.info = info;
      await app.syncLocale(info.locale);
    } catch (e) {
      if (current !== version) return;
      app.failure(e, {
        action: 'Retry',
        onAction: () => readInfo(app),
      });
      return;
    }
    if (current === version) schedule(app);
  }
  function start(app: LiveView, fresh = false) {
    stop();
    if (!app.signedIn || document.hidden) return;
    const overview = ['overview', 'history', 'screen', 'sensors'].includes(app.tab);
    const samples = overview || (app.tab === 'system' && app.diagnostics);
    const path = app.tab === 'mqtt' ? 'status' : samples ? 'samples' : null;
    // Retain a populated view while reconnecting or moving between live pages.
    if (!overview) app.readings = [];
    if (path !== 'status') app.health = null;
    app.feed = app.readings.length || app.health ? 'online' : '';
    if (path) {
      unsubscribe = subscribe(
        path,
        (value) => {
          if ('connected' in value) app.health = value;
          else if (overview) {
            if (!Array.isArray(value.readings) || value.readings.length !== 5) throw new TypeError();
            app.info.calibration = value.calibration;
            app.readings = value.readings;
          } else app.info.samples = value.samples;
          app.feed = 'online';
          app.syncLocale(value.locale).catch((e) => app.failure(e));
        },
        (e) => {
          app.feed = 'offline';
          if (path === 'status') app.health = null;
          else if (overview) app.readings = [];
          else app.info.samples = [];
          if (e === 401) app.failure(e);
        },
      );
    }
    if (!fresh && ['overview', 'screen', 'wifi', 'system', 'regional', 'sensors'].includes(app.tab)) {
      readInfo(app);
    } else schedule(app);
  }
  return { start, stop, schedule };
}
