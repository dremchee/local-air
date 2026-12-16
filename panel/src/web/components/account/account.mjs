import { request } from '../../api.mjs';

export const account = {
  get passwordLength() {
    return this.words.WebPasswordLength.replace(
      '{min}',
      document.querySelector('#account [name=password]').minLength,
    );
  },
  async submitAccount(event) {
    if (this.busy) return;
    const { current, password, again } = Object.fromEntries(new FormData(event.target));
    if (password !== again) {
      this.fieldError = 'PasswordMismatch';
      return;
    }
    if (password === current) {
      this.fieldError = 'PasswordUnchanged';
      return;
    }
    this.operation = 'password';
    try {
      await request('password', { current, password });
      this.initial = false;
      this.signOut('WebPasswordChanged');
    } catch (e) {
      if (e === 403) this.fieldError = 'IncorrectPassword';
      else this.failure(e);
    } finally {
      this.operation = '';
    }
  },
};
