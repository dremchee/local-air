import { useData, useRoute, withBase, type Theme } from 'vitepress'
import { h, onMounted, watch } from 'vue'
import DefaultTheme from 'vitepress/theme'
import { chapters } from '../chapters'
import ImageViewer from './ImageViewer.vue'
import InstallerDownload from './InstallerDownload.vue'
import UsbProbe from './UsbProbe.vue'
import './style.css'

export default {
  extends: DefaultTheme,
  Layout: () => h(DefaultTheme.Layout, null, {
    'doc-after': () => h(ImageViewer),
  }),
  enhanceApp({ app }) {
    app.component('InstallerDownload', InstallerDownload)
    app.component('UsbProbe', UsbProbe)
  },
  setup() {
    const { page, hash } = useData()
    const route = useRoute()
    onMounted(() => {
      // VitePress resolves old .html bookmarks internally but leaves the initial URL unchanged.
      if (!page.value.isNotFound && location.pathname.endsWith('.html')) {
        history.replaceState(history.state, '', route.path + location.search + location.hash)
      }
      watch([page, hash], ([current, fragment]) => {
        if (!fragment) return
        const path = current.relativePath.replace(/\.md$/, '')
        const key = path.replace(/^ru\//, '')
        if (!Object.hasOwn(chapters, key)) return
        const topic = chapters[key as keyof typeof chapters].find(item =>
          item.sections.includes(fragment.slice(1)),
        )
        if (topic) {
          const target = withBase('/' + path + '/' + topic.slug)
          window.location.replace(target + window.location.search + fragment)
        }
      }, { immediate: true, flush: 'post' })
    })
  },
} satisfies Theme
