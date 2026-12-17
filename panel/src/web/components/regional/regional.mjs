import { changed, request } from '../../api.mjs';

export const regionalDraft = (r) => ({ ...r, location: r.place ? 'selected-place' : r.location || '' });

export const regional = {
  get zoneLocked() {
    return this.regional.automatic && !this.info.recover;
  },
  get canSetTime() {
    return this.info.recover || (!this.regional.automatic && !!this.info.local);
  },
  get regionalDirty() {
    return (
      !!this.saved.regional &&
      (changed(this.regional, regionalDraft(this.saved.regional)) || !!(this.canSetTime && this.manualTime))
    );
  },
  get weatherKeyed() {
    return this.weather.kind === 'weather_api' || this.weather.kind === 'open_weather';
  },
  get weatherSaved() {
    return !!this.saved.weather?.saved?.includes(this.weather.kind);
  },
  get weatherPlaceholder() {
    if (this.weatherSaved) return this.words.WebWeatherKeep;
    return this.weather.kind === 'local' ? 'http://192.168.1.25:8080/weather' : 'https://…';
  },
  get weatherActive() {
    return this.saved.weather?.kind === this.weather.kind;
  },
  clearWeatherSecrets() {
    this.$refs.weatherUrl.clear();
    this.$refs.weatherKey.clear();
  },
  resetWeather() {
    const w = this.saved.weather;
    // Open the active web source, else the last configured one.
    const kind = w?.saved?.includes(w.kind) ? w.kind : w?.saved?.at(-1) || 'weather_api';
    this.weather = { ...w?.fields, kind };
    this.clearWeatherSecrets();
  },
  weatherEdit() {
    const { kind, ...fields } = this.weather;
    const secret = (ref) => this.$refs[ref].input.value.trim() || null;
    if (kind === 'json') return { kind, url: secret('weatherUrl'), fields };
    if (kind === 'local') return { kind, url: secret('weatherUrl') };
    return { kind, api_key: secret('weatherKey') };
  },
  async submitWeather() {
    const current = this.saved.weather;
    if (this.busy || !current) return;
    this.operation = 'weather';
    const failed = {
      json: 'WebWeatherFailed',
      local: 'WebWeatherUrlFailed',
      weather_api: 'WebWeatherKeyFailed',
      open_weather: 'WebWeatherKeyFailed',
    }[this.weather.kind];
    try {
      const { ticket } = await request('weather', { revision: current.revision, ...this.weatherEdit() });
      const deadline = Date.now() + 22000;
      while (Date.now() < deadline) {
        await new Promise((resolve) => setTimeout(resolve, 600));
        if (this.saved.weather !== current) return;
        const result = await request('weather/result', { ticket });
        if (this.saved.weather !== current) return;
        if (result.pending) continue;
        this.saved.weather = result.weather;
        this.resetWeather();
        this.toast.success('SettingsSaved');
        return;
      }
      if (this.tab === 'regional') this.toast.error('WebError', this.reloadAction());
    } catch (e) {
      if (this.saved.weather !== current || (this.tab !== 'regional' && e !== 401)) return;
      if (e === 422) this.toast.error(failed);
      else if (e === 424) this.toast.error('WebWeatherNoCity');
      else this.failure(e);
    } finally {
      this.operation = '';
    }
  },
  submitRegional() {
    const after = { ...this.regional, location: this.regional.location || null };
    if (after.location === 'selected-place') after.location = this.saved.regional.location;
    else delete after.place;
    const local = this.canSetTime && this.manualTime ? this.manualTime.split(/[-T:]/).map(Number) : null;
    return this.save('regional', { before: this.saved.regional, after, local, second: this.second });
  },
};
