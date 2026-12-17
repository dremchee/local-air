import { request } from '../../api.mjs';
import { regionalAfter, regionalDraft } from '../regional/regional.mjs';

// The local forecast server and the JSON feed are one choice in the form.
// An old Mac relay profile shows as Open-Meteo, which replaces it once applied.
const weatherChoice = (kind) =>
  ({ local: 'custom', json: 'custom', open_meteo: 'open_meteo_direct' })[kind] ?? kind;

export const place = {
  get locationDirty() {
    return !!this.saved.regional && this.regional.location !== regionalDraft(this.saved.regional).location;
  },
  async submitLocation() {
    if (this.busy) return;
    const draft = { ...regionalDraft(this.saved.regional), location: this.regional.location };
    this.operation = 'save';
    try {
      const result = await request('regional', {
        before: this.saved.regional,
        after: regionalAfter(this, draft),
        local: null,
        second: false,
      });
      if (result.info) this.info = result.info;
      this.saved.regional = result.regional;
      if (result.weather) this.saved.weather = result.weather;
      this.undo();
      this.toast.success('SettingsSaved');
    } catch (e) {
      this.failure(e);
    } finally {
      this.operation = '';
    }
  },
  get weatherCity() {
    return ['open_meteo_direct', 'met_norway', 'wttr', 'weather_api', 'open_weather'].includes(
      this.weather.kind,
    );
  },
  // The CSP build of Alpine has no optional chaining in templates.
  get weatherCityName() {
    return this.saved.weather?.city || this.words.WebWeatherNoCity;
  },
  get weatherCurrentOnly() {
    return ['met_norway', 'wttr', 'weather_api', 'open_weather'].includes(this.weather.kind);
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
    this.weather = { ...w?.fields, kind: weatherChoice(w?.kind) || 'off' };
    this.clearWeatherSecrets();
  },
  weatherEdit() {
    const { kind, ...fields } = this.weather;
    const secret = (ref) => this.$refs[ref].input.value.trim() || null;
    if (kind === 'weather_api' || kind === 'open_weather') return { kind, api_key: secret('weatherKey') };
    if (kind !== 'custom') return { kind };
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
    const failed =
      {
        json: 'WebWeatherFailed',
        local: 'WebWeatherUrlFailed',
        weather_api: 'WebWeatherKeyFailed',
        open_weather: 'WebWeatherKeyFailed',
      }[edit.kind] ?? 'ForecastError';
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
      if (this.tab === 'location') this.toast.error('WebError', this.reloadAction());
    } catch (e) {
      if (this.saved.weather !== current || (this.tab !== 'location' && e !== 401)) return;
      if (e === 422) this.toast.error(failed);
      else if (e === 424) this.toast.error('WebWeatherNoCity');
      else this.failure(e);
    } finally {
      this.operation = '';
    }
  },
};
