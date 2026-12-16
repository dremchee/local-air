import { changed } from '../../api.mjs';
import { language } from '../../locale.mjs';

export const sensorDraft = (s) => ({
  pm25: s.pm25,
  offsets: s.offsets.map((o, index) => ({
    index,
    value: o.milli / 1000,
    percent: o.percent,
    fixed: index === 4,
  })),
});

export const sensors = {
  get sensorsDirty() {
    return !!this.saved.sensors && changed(this.sensors, sensorDraft(this.saved.sensors));
  },
  metric(index) {
    return ['PM2.5', 'tVOC', 'CO₂', this.words.Humidity, this.words.Temperature][index];
  },
  unit(index) {
    return [this.words.Micrograms, 'ppb', 'ppm', this.words.PercentagePoints, '°C'][index];
  },
  maximum(row) {
    return row.percent ? 100 : language.limits[row.index];
  },
  minimum(row) {
    return -this.maximum(row);
  },
  submitSensors() {
    const offsets = this.sensors.offsets.map((o) => ({
      milli: Math.round(o.value * 1000),
      percent: o.percent,
    }));
    return this.save('sensors', { before: this.saved.sensors, after: { pm25: this.sensors.pm25, offsets } });
  },
};
