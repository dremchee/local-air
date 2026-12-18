import type { Reading } from './types';
export type Card = ReturnType<typeof makeCard>;
export function makeCard(sensor: Reading, index: number) {
  const { display: reading, unit, label, active, bands } = sensor;
  return {
    index,
    display: reading,
    unit,
    label,
    scale: bands.map(([limit, color, text], i) => ({
      text,
      color,
      current: i === active,
      range:
        i === 0 ? `≤ ${limit}` : limit == null ? `> ${bands[i - 1][0]}` : `> ${bands[i - 1][0]} … ≤ ${limit}`,
    })),
  };
}
