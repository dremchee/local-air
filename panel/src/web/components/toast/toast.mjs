const duration = { success: 3000, info: 4000, warning: 6000, error: 0 };
const limit = 3;

export function createToast() {
  let nextId = 0;
  const waiting = [];
  const timers = new Map();

  function schedule(toast, id) {
    const clock = timers.get(id);
    if (!clock?.remaining || clock.hover || clock.focus) return;
    clock.start = performance.now();
    clock.handle = setTimeout(() => toast.dismiss(id), clock.remaining);
  }

  return {
    items: [],
    success(key, options) {
      this.push('success', key, options);
    },
    info(key, options) {
      this.push('info', key, options);
    },
    warning(key, options) {
      this.push('warning', key, options);
    },
    error(key, options) {
      this.push('error', key, options);
    },
    push(kind, key, { action, onAction } = {}) {
      const existing = [...this.items, ...waiting].find((item) => item.key === key && item.kind === kind);
      if (existing) {
        Object.assign(existing, { action, onAction });
        const clock = timers.get(existing.id);
        if (clock) {
          clearTimeout(clock.handle);
          clock.remaining = duration[kind];
          schedule(this, existing.id);
        }
        return;
      }
      waiting.push({ id: ++nextId, kind, key, action, onAction });
      this.showNext();
    },
    showNext() {
      if (!waiting.length || this.items.length >= limit) return;
      const item = waiting.shift();
      this.items.push(item);
      if (duration[item.kind]) {
        timers.set(item.id, { remaining: duration[item.kind] });
        schedule(this, item.id);
      }
    },
    pause(id, reason, paused) {
      const clock = timers.get(id);
      if (!clock) return;
      const running = !clock.hover && !clock.focus;
      clock[reason] = paused;
      if (running && paused) {
        clearTimeout(clock.handle);
        clock.remaining = Math.max(1, clock.remaining - (performance.now() - clock.start));
      } else if (!running && !paused) schedule(this, id);
    },
    act(item) {
      if (item.action === 'Retry') this.dismiss(item.id);
      item.onAction();
    },
    dismiss(id) {
      clearTimeout(timers.get(id)?.handle);
      timers.delete(id);
      this.items = this.items.filter((item) => item.id !== id);
      this.showNext();
    },
    clear() {
      for (const clock of timers.values()) clearTimeout(clock.handle);
      timers.clear();
      waiting.length = 0;
      this.items = [];
    },
  };
}
