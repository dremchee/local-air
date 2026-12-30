// Same cell coverage, neighbor light and rounded tile as ui/savers/eyes/grid.rs.
const side = 720;
function ramp(t: number) {
  const v = Math.min(1, Math.max(0, t));
  return v * v * (3 - 2 * v);
}

// Cache one sprite per gray level. Only rewrite tiles whose brightness changed.
export function matrix(canvas: HTMLCanvasElement, n: number) {
  const ctx = canvas.getContext('2d', { alpha: false })!;
  const pitch = side / n;
  const image = ctx.createImageData(side, side);
  const pixels = new Uint32Array(image.data.buffer);
  const tiles = new Uint32Array(256 * pitch * pitch);
  const center = (pitch - 1) / 2;
  const scale = pitch / 15;
  const edge = (x: number) => Math.max(0, Math.abs(x - center) - 3.8 * scale);
  for (let i = 0; i < pitch * pitch; i++) {
    const d = Math.hypot(edge(i % pitch), edge(Math.floor(i / pitch))) - 2.2 * scale;
    const texture = Math.round(64 + 191 * ramp(0.5 - d / 2.5));
    for (let v = 0; v < 256; v++) {
      const gray = Math.round((v * texture) / 255);
      tiles[v * pitch * pitch + i] = 0xff000000 | (gray * 0x010101);
    }
  }
  const last = new Int16Array(n * n).fill(-1);
  const light = new Float32Array(n * n);
  const peak = new Float32Array(n * n);
  let previous = 0;
  function paint(now: number, trail: boolean) {
    const decay = trail ? Math.exp((previous - now) / 75) : 0;
    previous = now;
    for (let k = 0; k < light.length; k++) {
      peak[k] = Math.max(light[k], peak[k] * decay);
      light[k] += 0.22 * (peak[k] - light[k]);
    }
    let changed = false;
    for (let k = 0; k < light.length; k++) {
      const col = k % n,
        row = Math.floor(k / n);
      const spill =
        col && row && col < n - 1 && row < n - 1
          ? 21 * (light[k - 1] + light[k + 1] + light[k - n] + light[k + n])
          : 0;
      const gray = Math.round(15 + spill + light[k] * (240 - spill));
      if (last[k] === gray) continue;
      changed = true;
      last[k] = gray;
      let src = gray * pitch * pitch;
      let dst = (row * side + col) * pitch;
      for (let y = 0; y < pitch; y++, src += pitch, dst += side)
        pixels.set(tiles.subarray(src, src + pitch), dst);
    }
    if (changed) ctx.putImageData(image, 0, 0);
  }
  return { light, paint };
}

// A byte of coverage per cell, encoded as hex by the panel. Center the ink
// of the entire time, preserving the narrow 1 and two clear columns per gap.
export function clock(
  light: Float32Array,
  n: number,
  time: string,
  glyphs: string[],
  caption: boolean,
  dim: boolean,
) {
  const chars = [...time].map((ch) => glyphs[ch === ':' ? 10 : Number(ch)]);
  const height = 16;
  const width = (g: string) => g.length / (2 * height);
  const total = chars.reduce((sum, g) => sum + width(g) + 2, -2);
  let x = (n - total) / 2;
  const top = (n - height) / 2 - (caption ? 2 : 0);
  chars.forEach((g, index) => {
    const w = width(g);
    const level = index === 2 && dim ? 0.22 : 1;
    for (let i = 0; i < g.length / 2; i++) {
      const coverage = parseInt(g.slice(2 * i, 2 * i + 2), 16);
      light[(top + Math.floor(i / w)) * n + x + (i % w)] = (level * coverage) / 255;
    }
    x += w + 2;
  });
}

// Sample the moving outlines at cell centers, so motion never moves the grid.
export function eyes(light: Float32Array, n: number, t: number, header: boolean, asleep: boolean) {
  const step = side / n;
  const breath = Math.sin(t * 1.72);
  const shift = header ? 70 : 0;
  const gaze = t % 12;
  const look = (from: number, to: number) => ramp((gaze - from) / 0.24) * ramp((to - gaze) / 0.24);
  const left = look(6.96, 10.92),
    right = look(1.92, 4.8);
  const x = 360 + 42 * right - 36 * left;
  const y = 352 + shift + 5 * breath + 12 * (left - right);
  const blink = (start: number) =>
    ramp(((t % 10.7) - start) / 0.084) * ramp((start + 0.245 - (t % 10.7)) / 0.144);
  const open = asleep ? 0 : 1 - Math.max(blink(2.26), blink(4.97), blink(5.32), blink(9.36));
  for (const sign of [-1, 1]) {
    const scale = sign > 0 ? 0.95 : 1;
    const w = 93 + open * ((102 + 2 * breath) * scale - 93);
    const h = 17 + open * (128 * (1 + 0.02 * breath) * scale - 17);
    const r = 0.72 * Math.min(w, h);
    const cx = x + 138 * sign;
    for (let j = 0; j < n; j++) {
      const dy = (j + 0.5) * step - y;
      if (Math.abs(dy) > h + 40) continue;
      for (let i = 0; i < n; i++) {
        const dx = (i + 0.5) * step - cx;
        if (Math.abs(dx) > w + step) continue;
        const u = Math.abs(dx) - w + r;
        const v = Math.abs(dy + (asleep ? 34 * ((dx / w) ** 2 - 0.42) : 0)) - h + r;
        const distance = Math.hypot(Math.max(0, u), Math.max(0, v)) + Math.min(0, Math.max(u, v)) - r;
        light[j * n + i] = ramp(0.5 - distance / (step * 0.8));
      }
    }
  }
  if (asleep) {
    for (const [px, py, width] of [
      [466, 250, 4],
      [555, 160, 5],
    ]) {
      const col = Math.floor(px / step);
      const row = Math.floor((py + shift + breath * 7) / step);
      for (let j = 0; j < width; j++)
        for (let i = 0; i < width; i++)
          if (j === 0 || j === width - 1 || i + j === width - 1) light[(row + j) * n + col + i] = 1;
    }
  }
}
