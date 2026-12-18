import { defineConfig } from 'vitepress'

const base = process.env.SITE_BASE || '/'
if (!base.startsWith('/') || !base.endsWith('/')) {
  throw new Error('SITE_BASE must begin and end with /')
}

export default defineConfig({
  lang: 'ru-RU',
  title: 'Local Air',
  description: 'Локальная прошивка для Qingping CGS1',
  base,
  head: [['link', { rel: 'icon', type: 'image/svg+xml', href: base + 'favicon.svg' }]],
  srcExclude: ['README.md'],
  themeConfig: {
    siteTitle: 'Local Air · CGS1',
    nav: [
      { text: 'Установка', link: '/install' },
      { text: 'Руководство', link: '/guide' },
      { text: 'Обновление', link: '/ota' },
    ],
    sidebar: [
      {
        text: 'Начало работы',
        items: [
          { text: 'Установка по USB', link: '/install' },
          { text: 'Настройка прибора', link: '/guide' },
          { text: 'Обновление по Wi-Fi', link: '/ota' },
        ],
      },
      {
        text: 'Разработка',
        items: [
          { text: 'Сборка из исходников', link: '/build' },
          { text: 'Документы и API', link: '/reference' },
        ],
      },
    ],
    outline: { level: [2, 3], label: 'На этой странице' },
    docFooter: { prev: 'Назад', next: 'Далее' },
    returnToTopLabel: 'К началу',
    sidebarMenuLabel: 'Разделы',
    darkModeSwitchLabel: 'Оформление',
    search: { provider: 'local' },
    footer: { message: 'Независимый проект для Qingping CGS1.' },
  },
})
