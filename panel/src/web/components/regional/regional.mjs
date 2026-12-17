import { changed, request } from '../../api.mjs';

// Servers are typed in one field, separated by commas or spaces.
const timeList = (text) => text.split(/[\s,]+/).filter(Boolean);

export const regionalDraft = (r) => ({ ...r, location: r.place ? 'selected-place' : r.location || '' });

export function regionalAfter(state, draft) {
  const after = { ...draft, location: draft.location || null };
  if (after.location === 'selected-place') after.location = state.saved.regional.location;
  else delete after.place;
  return after;
}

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
      (changed({ ...this.regional, location: '' }, { ...regionalDraft(this.saved.regional), location: '' }) ||
        !!(this.canSetTime && this.manualTime))
    );
  },
  get timeDirty() {
    return !!this.saved.time && changed(timeList(this.timeServers), this.saved.time.servers);
  },
  // Shown in the empty field: the public servers used after the DHCP ones.
  get timeDefaults() {
    return (this.saved.time?.defaults || []).join(', ');
  },
  get timeDefaultsNote() {
    return `${this.words.WebTimeServersDefault} ${this.timeDefaults}`;
  },
  resetTime() {
    this.timeServers = (this.saved.time?.servers || []).join(', ');
  },
  async submitTime() {
    if (this.busy) return;
    this.operation = 'time';
    try {
      const result = await request('time', {
        before: this.saved.time.servers,
        servers: timeList(this.timeServers),
      });
      this.saved.time = result.time;
      this.resetTime();
      this.toast.success('SettingsSaved');
    } catch (e) {
      this.failure(e);
    } finally {
      this.operation = '';
    }
  },
  submitRegional() {
    // The city is saved from the Location tab.
    const draft = { ...this.regional, location: regionalDraft(this.saved.regional).location };
    const local = this.canSetTime && this.manualTime ? this.manualTime.split(/[-T:]/).map(Number) : null;
    return this.save('regional', {
      before: this.saved.regional,
      after: regionalAfter(this, draft),
      local,
      second: this.second,
    });
  },
};
