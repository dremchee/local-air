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
  get weatherConfigured() {
    return !!this.saved.weather?.configured;
  },
  get weatherPlaceholder() {
    return this.weatherConfigured ? this.words.WebWeatherKeep : 'https://…';
  },
  get weatherActive() {
    return !!this.saved.weather?.active;
  },
  resetWeather() {
    this.weather = { ...this.saved.weather?.fields };
    this.$refs.weatherUrl.clear();
  },
  async submitWeather() {
    const current = this.saved.weather;
    if (this.busy || !current) return;
    this.operation = 'weather';
    try {
      const { ticket } = await request('weather', {
        revision: current.revision,
        url: this.$refs.weatherUrl.input.value.trim() || null,
        fields: { ...this.weather },
      });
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
      if (e === 422) this.toast.error('WebWeatherFailed');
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
