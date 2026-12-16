export const dialogs = {
  ask(action) {
    this.action = action;
    this.$refs.action.showModal();
  },
  get actionTitle() {
    if (this.action === 'reload') return this.words.WebReload;
    if (this.action === 'stop') return this.words.WebStop;
    if (this.action === 'reset') return this.words.ResetQuestion;
    return this.action === 'forget' ? this.words.ForgetNetworkQuestion : this.wifi.ssid;
  },
  get actionHint() {
    if (this.action === 'reload') return this.words.WebReloadHint;
    if (this.action === 'stop') return this.words.WebStopHint;
    if (this.action === 'reset') return `${this.words.ResetScope} ${this.words.ResetPreserved}`;
    return this.words.WifiSwitchHint;
  },
  get actionLabel() {
    if (this.action === 'reload') return this.words.WebReload;
    if (this.action === 'stop') return this.words.WebStop;
    return this.action === 'reset'
      ? this.words.Reset
      : this.action === 'forget'
        ? this.words.Forget
        : this.words.Join;
  },
  cancelAction() {
    this.pendingWifi = null;
    this.$refs.action.close();
  },
  async perform() {
    const wifi = this.pendingWifi;
    this.cancelAction();
    if (this.action === 'reload') return this.reload();
    if (this.action === 'reset') {
      const { display, sensors, regional } = this.saved;
      await this.run('reset', { confirm: true, display, sensors, regional });
    } else if (this.action === 'stop') {
      await this.run('stop', { confirm: true });
    } else if (wifi) {
      this.backToNetworks();
      await this.run('wifi', wifi);
    }
  },
};
