import { changed, copy } from '../../api.mjs';

const two = (n) => String(n).padStart(2, '0');
const timeString = (n) => `${two(Math.floor(n / 60))}:${two(n % 60)}`;
const minutes = (s) => Number(s.slice(0, 2)) * 60 + Number(s.slice(3));
export const displayDraft = (d) => ({ ...copy(d), from: timeString(d.from), to: timeString(d.to) });

export const display = {
  get brightnessFill() {
    const { min, max } = document.querySelector('#light input');
    return { '--fill': `${(100 * ((this.display.manual ?? min) - min)) / (max - min)}%` };
  },
  get percent() {
    return `${Math.round(this.display.manual / 10)} %`;
  },
  get displayDirty() {
    return !!this.saved.display && changed(this.display, displayDraft(this.saved.display));
  },
  submitDisplay() {
    const d = this.display;
    return this.save('display', {
      before: this.saved.display,
      after: { ...d, from: minutes(d.from), to: minutes(d.to) },
    });
  },
  previewSaver() {
    return this.run('preview', {});
  },
};
