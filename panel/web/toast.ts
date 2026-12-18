import { reactive } from 'vue';
type Kind = keyof typeof duration;
export interface ToastAction {
  action?: string;
  onAction?: () => void;
}
interface Item extends ToastAction {
  id: number;
  key: string;
  kind: Kind;
}
interface Clock {
  remaining: number;
  start?: number;
  handle?: ReturnType<typeof setTimeout>;
  hover?: boolean;
  focus?: boolean;
}
const duration = { success: 3000, info: 4000, warning: 6000, error: 0 };
const limit = 3;

export function createToast() {
  let nextId = 0;
  const waiting: Item[] = [];
  const timers = new Map<number, Clock>();

  function schedule(id: number) {
    const clock = timers.get(id);
    if (!clock?.remaining || clock.hover || clock.focus) return;
    clock.start = performance.now();
    clock.handle = setTimeout(() => toast.dismiss(id), clock.remaining);
  }

  const toast = reactive({
    items: [] as Item[],
    success(key: string, options?: ToastAction) {
      this.push('success', key, options);
    },
    info(key: string, options?: ToastAction) {
      this.push('info', key, options);
    },
    warning(key: string, options?: ToastAction) {
      this.push('warning', key, options);
    },
    error(key: string, options?: ToastAction) {
      this.push('error', key, options);
    },
    push(kind: Kind, key: string, { action, onAction }: ToastAction = {}) {
      const existing = [...this.items, ...waiting].find((item) => item.key === key && item.kind === kind);
      if (existing) {
        Object.assign(existing, { action, onAction });
        const clock = timers.get(existing.id);
        if (clock) {
          clearTimeout(clock.handle);
          clock.remaining = duration[kind];
          schedule(existing.id);
        }
        return;
      }
      waiting.push({ id: ++nextId, kind, key, action, onAction });
      this.showNext();
    },
    showNext() {
      if (this.items.length >= limit) return;
      const item = waiting.shift();
      if (!item) return;
      this.items.push(item);
      if (duration[item.kind]) {
        timers.set(item.id, { remaining: duration[item.kind] });
        schedule(item.id);
      }
    },
    pause(id: number, reason: 'hover' | 'focus', paused: boolean) {
      const clock = timers.get(id);
      if (!clock) return;
      const running = !clock.hover && !clock.focus;
      clock[reason] = paused;
      if (running && paused) {
        clearTimeout(clock.handle);
        clock.remaining = Math.max(1, clock.remaining - (performance.now() - (clock.start ?? 0)));
      } else if (!running && !paused) schedule(id);
    },
    act(item: Item) {
      if (item.action === 'Retry') this.dismiss(item.id);
      item.onAction?.();
    },
    dismiss(id: number) {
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
  });
  return toast;
}
