import { request } from './api.mjs';

// Only a live view owns a stream. Fall back to one lightweight GET at a time
// when the panel's stream slots are full or the connection is interrupted.
function subscribe(path, receive, failure) {
  let source;
  let timeout;
  let stopped = false;
  function close() {
    clearTimeout(timeout);
    source?.close();
    source = null;
  }
  async function fallback() {
    if (stopped) return;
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
      receive(JSON.parse(event.data));
    };
    source.addEventListener('ping', () => {
      if (source) heartbeat();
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
  let unsubscribe;
  let timer;
  let version = 0;
  function stop() {
    version++;
    clearTimeout(timer);
    unsubscribe?.();
    unsubscribe = null;
  }
  function schedule(app) {
    clearTimeout(timer);
    if (!app.signedIn || document.hidden) return;
    const { tab, info } = app;
    const pending =
      (tab === 'wifi' && info.wifiBusy) ||
      (tab === 'system' && info.checking) ||
      (tab === 'mqtt' && (info.sending || info.report));
    // The clock is displayed to the minute. All other idle forms need no timer.
    const delay = pending ? 1000 : tab === 'regional' ? 60000 : 0;
    if (delay) timer = setTimeout(() => readInfo(app), delay);
  }
  async function readInfo(app) {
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
  function start(app, fresh = false) {
    stop();
    if (!app.signedIn || document.hidden) return;
    const path = app.tab === 'mqtt' ? 'status' : app.tab === 'system' && app.diagnostics ? 'samples' : null;
    if (path) {
      unsubscribe = subscribe(
        path,
        (value) => {
          if (path === 'status') app.health = value;
          else app.info.samples = value.samples;
          app.syncLocale(value.locale).catch((e) => app.failure(e));
        },
        (e) => {
          if (path === 'status') app.health = null;
          if (e === 401) app.failure(e);
        },
      );
    }
    if (!fresh && ['wifi', 'system', 'regional', 'sensors'].includes(app.tab)) {
      readInfo(app);
    } else schedule(app);
  }
  return { start, stop, schedule };
}
