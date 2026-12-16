import { request } from '../../api.mjs';
import { resetSecrets } from '../password/password.mjs';

export const login = {
  get noteText() {
    if (this.note === 'WebPreviewLogin') return `${this.words.WebPreviewLogin} · root / root`;
    return this.words[this.note] || '';
  },
  async login(event) {
    if (this.busy) return;
    const data = Object.fromEntries(new FormData(event.target));
    this.operation = 'login';
    this.noteClass = '';
    this.note = this.initial && !this.preview ? 'WebApproveHint' : 'MqttChecking';
    try {
      await request('login', data);
      resetSecrets();
      this.tab = 'mqtt';
      await this.load();
    } catch (e) {
      this.note =
        { 401: 'WebBadLogin', 403: 'WebDenied', 429: 'WebTooMany', 503: 'WebBusy' }[e] || 'WebError';
      this.noteClass = 'error';
    } finally {
      this.operation = '';
    }
  },
};
