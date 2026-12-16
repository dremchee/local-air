export const system = {
  get versionText() {
    const [station, panel] = this.info.versions || [];
    return (
      (this.info.trial ? this.words.TrialDisplay : this.words.BaseDisplay) +
      (station ? ` · ${panel} / ${station}` : '')
    );
  },
  sampleLine(s, i) {
    const reading = s.raw == null ? '—' : `${s.raw} ${i === 3 ? '%' : this.unit(i)}`;
    return [
      `${this.words.DiagnosticRaw} ${reading}`,
      `${this.words.DiagnosticAge} ${s.age == null ? '—' : `${s.age} ${this.words.DiagnosticMs}`}`,
      `${this.words.DiagnosticPolls} ${s.polls ?? '—'}`,
      `${this.words.DiagnosticErrors} ${s.failures ?? '—'}`,
    ].join(' · ');
  },
  verify() {
    return this.run('verify', {});
  },
  confirmReset() {
    this.ask('reset');
  },
};
