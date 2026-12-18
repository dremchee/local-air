import type { Theme } from 'vitepress'
import DefaultTheme from 'vitepress/theme'
import UsbProbe from './UsbProbe.vue'
import './style.css'

export default {
  extends: DefaultTheme,
  enhanceApp({ app }) {
    app.component('UsbProbe', UsbProbe)
  },
} satisfies Theme
