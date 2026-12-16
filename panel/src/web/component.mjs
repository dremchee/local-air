// Each template is registered once, before Alpine walks the light DOM.
export class Component extends HTMLElement {
  connectedCallback() {
    if (this.hasAttribute('data-cgs')) return;
    this.setAttribute('data-cgs', '');
    const template = document.getElementById(this.localName);
    this.append(document.importNode(template.content, true));
  }
}

export function registerComponents(overrides = {}) {
  for (const { id } of document.querySelectorAll('template[id^="cgs-"]')) {
    customElements.define(id, overrides[id] ?? class extends Component {});
  }
}
