import { copy } from '../../api.mjs';

function validate(b) {
  const octets = b.host.split('.').map(Number);
  const [a, c] = octets;
  if (
    octets.length !== 4 ||
    octets.some((n) => !Number.isInteger(n) || n < 0 || n > 255) ||
    octets.join('.') !== b.host ||
    !(a === 10 || a === 127 || (a === 192 && c === 168) || (a === 172 && c >= 16 && c <= 31))
  )
    return 'MqttPrivateIp';
  if (b.suffix.startsWith('sim_')) return 'MqttReservedId';
  if (b.password !== null && Boolean(b.username) !== Boolean(b.password)) return 'MqttInvalidAuth';
}

export const mqtt = {
  get canQingping() {
    return this.health?.qingping === true;
  },
  get native() {
    return this.mqtt.format === 'local_air';
  },
  get client() {
    return `${this.words.MqttId} · local_air_${this.mqtt.suffix || ''}`;
  },
  get destination() {
    const b = this.mqtt;
    const format = this.native ? this.words.MqttLocal : 'Qingping';
    const discovery = this.native && b.discovery ? ' + HA Discovery' : '';
    return `${b.host}:${b.port} · ${format}${discovery}`;
  },
  get formatHint() {
    return this.native
      ? `local-air/device/local_air_${this.mqtt.suffix}/…`
      : `qingping/<MAC>/up · sensorData. ${this.words.MqttDiscoveryOff}`;
  },
  get keepPassword() {
    const old = this.saved.mqtt;
    return (
      old?.has_password &&
      !this.mqtt.password &&
      ['username', 'host', 'port'].every((k) => this.mqtt[k] === old[k])
    );
  },
  get passwordHint() {
    return this.keepPassword ? this.words.PasswordSaved : '';
  },
  get authHint() {
    if (this.keepPassword) return this.words.MqttKeepPassword;
    return this.mqtt.username ? this.words.MqttPasswordRequired : this.words.MqttAnonymousHint;
  },
  get mqttLocked() {
    return this.busy || !this.saved.mqtt || this.health?.source === 'cli';
  },
  get mqttDirty() {
    return (
      !this.mqttLocked &&
      (Boolean(this.mqtt.password) ||
        Object.keys(this.saved.mqtt).some((k) => this.saved.mqtt[k] !== this.mqtt[k]))
    );
  },
  get status() {
    const h = this.health;
    if (!h) return { label: this.words.MqttUnknown };
    if (h.source === 'cli') return { label: this.words.MqttManaged };
    if (h.error) return { label: this.words.MqttApplyError, state: 'offline' };
    if (h.pending || (!h.demo && h.revision !== this.saved.mqtt?.revision))
      return { label: this.words.MqttApplying };
    if (!this.saved.mqtt?.enabled) return { label: this.words.Disabled };
    return h.connected
      ? { label: this.words.MqttConnected, state: 'online' }
      : { label: this.words.MqttDisconnected, state: 'offline' };
  },
  submitMqtt() {
    if (!this.mqttDirty) return;
    const error = validate({ ...this.mqtt, password: this.keepPassword ? null : this.mqtt.password });
    if (error) {
      this.fieldError = error;
      return;
    }
    if (!this.mqtt.enabled) return this.apply();
    this.$refs.confirm.showModal();
  },
  cancel() {
    this.$refs.confirm.close();
  },
  apply() {
    this.cancel();
    const payload = copy(this.mqtt);
    delete payload.has_password;
    if (this.keepPassword) payload.password = null;
    return this.save('mqtt', payload);
  },
  get canReport() {
    return (
      !!this.saved.mqtt &&
      this.health?.report &&
      this.health?.connected &&
      this.health.revision === this.saved.mqtt?.revision
    );
  },
  get reportLabel() {
    return this.info.report || this.words.MqttReport;
  },
  report() {
    return this.run('report', { revision: this.saved.mqtt.revision });
  },
};
