const pageSize = 8;

export const wifi = {
  wifiPage: 1,
  // Saved networks the last scan did not find go under their own heading.
  get nearbyNetworks() {
    return this.info.networks.filter((n) => !n.away);
  },
  get awayNetworks() {
    return this.info.networks.filter((n) => n.away);
  },
  get wifiPages() {
    return Math.max(1, Math.ceil(this.nearbyNetworks.length / pageSize));
  },
  get currentWifiPage() {
    return Math.min(this.wifiPage, this.wifiPages);
  },
  get wifiNetworks() {
    const start = (this.currentWifiPage - 1) * pageSize;
    return this.nearbyNetworks.slice(start, start + pageSize);
  },
  get wifiPageLabel() {
    return `${this.currentWifiPage} / ${this.wifiPages}`;
  },
  previousNetworks() {
    this.wifiPage = Math.max(1, this.currentWifiPage - 1);
  },
  nextNetworks() {
    this.wifiPage = Math.min(this.wifiPages, this.currentWifiPage + 1);
  },
  backToNetworks() {
    this.wifiEditor = false;
    this.wifi = {};
    this.$refs.wifiPassword.clear();
  },
  get wifiLocked() {
    return this.busy || this.info.wifiBusy;
  },
  get secured() {
    return this.wifi.security !== 'Open';
  },
  get needsPassword() {
    return this.secured && !this.wifi.saved;
  },
  get wifiPlaceholder() {
    return this.wifi.saved ? this.words.PasswordSaved : '';
  },
  networkLabel(n) {
    return (n.connected ? `${this.words.WifiConnected} · ` : '') + n.label;
  },
  scan() {
    this.wifiPage = 1;
    return this.run('wifi', { action: 'scan' });
  },
  chooseWifi(n) {
    this.wifi = {
      ssid: n.ssid,
      security: n.security,
      saved: n.saved,
      away: !!n.away,
      hidden: !n.ssid,
      password: '',
    };
    this.wifiEditor = true;
    this.$nextTick(() => this.$refs.networkBack.focus());
  },
  otherWifi() {
    this.chooseWifi({ ssid: '', security: 'Wpa2', saved: false });
  },
  joinWifi() {
    const { hidden, ssid, password, security, saved } = this.wifi;
    const useSaved = saved && !password;
    this.pendingWifi = useSaved
      ? { action: 'saved', ssid }
      : { action: 'connect', hidden, ssid, security, password: this.secured ? password : '' };
    this.ask('join');
  },
  forgetWifi() {
    this.pendingWifi = { action: 'forget', ssid: this.wifi.ssid };
    this.ask('forget');
  },
};
