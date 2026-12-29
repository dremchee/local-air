import type { Slot } from './types';

// Use the same precision and converted units as the points shown by the device.
export function statistics(slots: Slot[]) {
  let min = Infinity,
    max = -Infinity,
    total = 0,
    count = 0,
    digits = 0;
  let range = false;
  for (const [, , high, low] of slots) {
    if (!high) continue;
    const hi = Number(high[0]),
      lo = Number(low?.[0] ?? high[0]);
    if (!Number.isFinite(hi) || !Number.isFinite(lo)) continue;
    range ||= !!low;
    digits = Math.max(digits, high[0].split('.')[1]?.length ?? 0);
    min = Math.min(min, lo);
    max = Math.max(max, hi);
    total += hi;
    count++;
  }
  if (!count) return null;
  return {
    min: min.toFixed(digits),
    max: max.toFixed(digits),
    average: range ? null : (total / count).toFixed(Math.max(digits, 1)),
  };
}

// A missing endpoint is not a zero and must not extend the comparison window.
export function hourlyChange(slots: Slot[]) {
  if (slots.length !== 96) return null;
  const last = slots.at(-1)?.[2]?.[0],
    past = slots.at(-5)?.[2]?.[0];
  const change = Number(last) - Number(past);
  if (!Number.isFinite(change)) return null;
  const digits = last?.split('.')[1]?.length ?? 0;
  return (change > 0 ? '+' : change < 0 ? '−' : '') + Math.abs(change).toFixed(digits);
}

export function slotValue(slot: Slot) {
  const [, , high, low] = slot;
  if (!high) return null;
  return low ? low[0] + ' – ' + high[0] : high[0];
}

export function slotIndex(
  event: MouseEvent,
  count: number,
  bars = true,
  plot = event.currentTarget as Element,
) {
  const bounds = plot.getBoundingClientRect();
  // Click coordinates are integer CSS pixels, pointer moves can be fractional.
  // Match both to the same pixel center near an interval boundary.
  const fraction = (Math.floor(event.clientX) + 0.5 - bounds.left) / bounds.width;
  const index = bars ? Math.floor(fraction * count) : Math.round(fraction * (count - 1));
  return Math.max(0, Math.min(count - 1, index));
}
