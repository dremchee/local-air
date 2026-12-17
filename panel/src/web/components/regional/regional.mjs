import { changed, request } from '../../api.mjs';

export const regionalDraft = (r) => ({ ...r, location: r.place ? 'selected-place' : r.location || '' });

// The local forecast server and the JSON feed are one choice in the form.
const weatherChoice = (kind) => (kind === 'local' || kind === 'json' ? 'custom' : kind);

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
    const saved = this.saved.weather?.saved || [];
    return this.weather.kind === 'custom'
      ? saved.includes('local') || saved.includes('json')
      : saved.includes(this.weather.kind);
  },
  get weatherPlaceholder() {
    return this.weatherSaved ? this.words.WebWeatherKeep : 'https://…';
  },
  get weatherActive() {
    return weatherChoice(this.saved.weather?.kind) === this.weather.kind;
  },
  clearWeatherSecrets() {
    this.$refs.weatherUrl.clear();
    this.$refs.weatherKey.clear();
  },
  resetWeather() {
    const w = this.saved.weather;
    // Open the active web source, else the last configured one.
    const saved = (w?.saved || []).map(weatherChoice);
    const active = weatherChoice(w?.kind);
    const kind = saved.includes(active) ? active : saved.at(-1) || 'weather_api';
    this.weather = { ...w?.fields, kind };
    this.clearWeatherSecrets();
  },
  weatherEdit() {
    const { kind, ...fields } = this.weather;
    const secret = (ref) => this.$refs[ref].input.value.trim() || null;
    if (kind !== 'custom') return { kind, api_key: secret('weatherKey') };
    // Blank paths select the panel's own forecast format.
    if (!fields.temperature?.trim()) {
      if (Object.values(fields).some((v) => v?.trim())) return null;
      return { kind: 'local', url: secret('weatherUrl') };
    }
    return { kind: 'json', url: secret('weatherUrl'), fields };
  },
  async submitWeather() {
    const current = this.saved.weather;
    if (this.busy || !current) return;
    const edit = this.weatherEdit();
    if (!edit) {
      this.toast.error('WebCheckFields');
      return;
    }
    this.operation = 'weather';
    const failed = {
      json: 'WebWeatherFailed',
      local: 'WebWeatherUrlFailed',
      weather_api: 'WebWeatherKeyFailed',
      open_weather: 'WebWeatherKeyFailed',
    }[edit.kind];
    try {
      const { ticket } = await request('weather', { revision: current.revision, ...edit });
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
