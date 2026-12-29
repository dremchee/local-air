import { computed, onUnmounted, shallowRef, watch } from 'vue';

import { useStation } from './station';

// One ticker for the gallery and enlarged view. Device wall time is independent
// of the browser's zone. Interpolate between the panel's minute refreshes.
export function usePreviewClock() {
  const { tab, info, saved, language } = useStation();
  const visible = shallowRef(!document.hidden);
  const visibility = () => {
    visible.value = !document.hidden;
  };
  document.addEventListener('visibilitychange', visibility);
  onUnmounted(() => document.removeEventListener('visibilitychange', visibility));
  const tick = shallowRef(Date.now());
  const base = shallowRef<number | null>(null);
  watch(
    [() => tab.value === 'screen' && visible.value, info],
    ([active, snapshot], _, cleanup) => {
      if (!active) return;
      tick.value = Date.now();
      const [y, m, d, h, min] = snapshot.local?.split(/[- :]/).map(Number) ?? [];
      base.value = snapshot.local ? Date.UTC(y, m - 1, d, h, min, snapshot.second ?? 0) - tick.value : null;
      const timer = setInterval(() => (tick.value = Date.now()), 1000);
      cleanup(() => clearInterval(timer));
    },
    { immediate: true },
  );
  const pad = (n: number) => String(n).padStart(2, '0');
  const second = computed(() => (base.value === null ? null : Math.floor((base.value + tick.value) / 1000)));
  const minute = computed(() => (second.value === null ? null : Math.floor(second.value / 60)));
  const time = computed(() => {
    if (minute.value === null) return null;
    const date = new Date(minute.value * 60000);
    const hour = date.getUTCHours(),
      min = date.getUTCMinutes(),
      day = date.getUTCDate();
    const weekday = date
      .toLocaleDateString(language.value.locale, { weekday: 'short', timeZone: 'Etc/UTC' })
      .toUpperCase();
    const caption =
      weekday +
      ' ' +
      date.toLocaleDateString(language.value.locale, {
        day: '2-digit',
        month: '2-digit',
        timeZone: 'Etc/UTC',
      });
    return {
      h: pad(saved.value.regional.h24 ? hour : hour % 12 || 12),
      m: pad(min),
      hour,
      minute: min,
      weekday,
      day,
      caption,
    };
  });
  const now = computed(() => time.value && { ...time.value, second: (second.value ?? 0) % 60 });
  return { now, tick };
}
export type PreviewTime = ReturnType<typeof usePreviewClock>['now']['value'];

// Match the LCD bearings, two-column gaps and centered total ink width.
export function matrixClock(time: string, digits: number[][], grid: number, caption: boolean) {
  const width = (ch: string) => (ch === '1' ? 5 : ch === ':' ? 2 : 9);
  const total = [...time].reduce((n, ch) => n + width(ch) + 2, -2);
  let x = (grid - total) / 2;
  const top = grid / 2 - 8 - (caption ? 2 : 0);
  let path = '',
    dots = '';
  for (const ch of time) {
    if (ch === ':') {
      for (const row of [4, 10]) dots += `M${x} ${top + row}h2v2h-2z`;
    } else {
      const left = x - Number(ch === '1');
      digits[Number(ch)].forEach((mask, y) => {
        for (let col = 0; col < 9; col++)
          if (mask & (256 >> col)) path += `M${left + col} ${top + y}h1v1h-1z`;
      });
    }
    x += width(ch) + 2;
  }
  return { path, dots };
}
