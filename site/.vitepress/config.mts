import { fileURLToPath } from 'node:url'
import { defineConfigWithTheme, type DefaultTheme } from 'vitepress'
import { chapters } from './chapters'
import { repository } from './repository'
import { loadReleaseVersion } from './release'
import en from './theme/locales/en/navigation'
import ru from './theme/locales/ru/navigation'
import enDocs from './theme/locales/en/docs'
import ruDocs from './theme/locales/ru/docs'

const base = process.env.SITE_BASE || '/'
if (!base.startsWith('/') || !base.endsWith('/')) {
  throw new Error('SITE_BASE must begin and end with /')
}

function navigation(prefix: string, copy: typeof en, { topics }: typeof enDocs): DefaultTheme.Config {
  const page = (path: keyof typeof copy.pages, text = copy.pages[path]) => ({
    link: prefix + path, text,
  })
  const section = (key: keyof typeof chapters) => ({
    ...page(key),
    collapsed: true,
    items: chapters[key].map(({ slug }) => ({
      link: prefix + key + '/' + slug,
      text: topics[slug].title,
    })),
  })
  return {
    ...copy.theme,
    nav: [{ text: copy.pages.wizard, link: prefix }, page('docs')],
    sidebar: [
      {
        text: copy.start,
        items: [page('docs'), page('compare'), section('interface'), page('install'), page('guide')],
      },
      { text: copy.usage, items: [page('sensors'), page('web'), section('mqtt')] },
      { text: copy.maintenance, items: [page('backup'), page('ota'), page('cli'), page('troubleshooting')] },
      { text: copy.development, items: [page('simulator'), page('addons'), page('develop'), section('reference'), page('build'), page('signing')] },
    ],
    outline: { level: [2, 3], label: copy.outline },
    footer: { message: copy.footer },
  }
}

export default defineConfigWithTheme<DefaultTheme.Config & { releaseVersion?: string }>({
  title: 'Local Air',
  lang: 'en',
  appearance: 'dark',
  base,
  head: [['link', { rel: 'icon', type: 'image/svg+xml', href: base + 'favicon.svg?v=5' }]],
  srcDir: 'content',
  vite: {
    resolve: {
      alias: {
        '@panel': fileURLToPath(new URL('../../panel', import.meta.url)),
        '@assets': fileURLToPath(new URL('../../assets', import.meta.url)),
      },
    },
  },
  cleanUrls: true,
  markdown: {
    config(md) {
      // Reuse the translated column headings when tables stack on phones.
      md.core.ruler.after('inline', 'mobile-table-labels', ({ tokens }) => {
        let labels: string[] = []
        let column = 0
        tokens.forEach((token, index) => {
          if (token.type === 'table_open') labels = []
          if (token.type === 'tr_open') column = 0
          if (token.type === 'th_open') labels.push(tokens[index + 1].content)
          if (token.type === 'td_open') token.attrSet('data-label', labels[column++] || '')
        })
      })
    },
  },
  locales: {
    root: {
      label: en.label, lang: 'en', description: en.description,
      themeConfig: navigation('/', en, enDocs),
    },
    ru: {
      label: ru.label, lang: 'ru-RU', description: ru.description,
      themeConfig: { ...navigation('/ru/', ru, ruDocs), externalLinkIcon: true },
    },
  },
  themeConfig: {
    releaseVersion: await loadReleaseVersion(),
    logo: { src: '/favicon.svg?v=5', alt: '' },
    siteTitle: 'CGS1 <small>Local Air</small>',
    socialLinks: [{ icon: 'github', link: repository }],
    search: {
      provider: 'local',
      options: {
        translations: en.search,
        locales: { ru: { translations: ru.search } },
      },
    },
  },
})
