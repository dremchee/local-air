import { Component } from '../../component.mjs';
import { language } from '../../locale.mjs';

export class PasswordField extends Component {
  connectedCallback() {
    if (this.button) return;
    super.connectedCallback();
    this.input = this.querySelector('input');
    this.button = this.querySelector('button');
    this.button.onclick = () => {
      this.input.type = this.input.type === 'password' ? 'text' : 'password';
      this.syncLabel();
    };
    this.syncLabel();
  }

  syncLabel() {
    const visible = this.input.type === 'text';
    this.button.querySelector('use').setAttribute('href', visible ? '#eye-off' : '#eye');
    this.button.setAttribute('aria-pressed', String(visible));
    this.button.setAttribute(
      'aria-label',
      visible ? language.words.HidePassword : language.words.ShowPassword,
    );
  }

  clear() {
    this.input.value = '';
    this.input.type = 'password';
    this.syncLabel();
  }
}

export function resetSecrets() {
  for (const field of document.querySelectorAll('cgs-password')) field.clear();
}
