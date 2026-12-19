import { defineConfig, type DefaultTheme } from 'vitepress'
import { chapters } from './chapters'
import { repository } from './repository'

const base = process.env.SITE_BASE || '/'
if (!base.startsWith('/') || !base.endsWith('/')) {
  throw new Error('SITE_BASE must begin and end with /')
}

function navigation(ru: boolean): DefaultTheme.Config {
  const prefix = ru ? '/ru/' : '/'
  const page = (path: string, en: string, translated: string) => ({
    link: prefix + path, text: ru ? translated : en,
  })
  const docs = page('docs', 'Documentation', 'Документация')
  const section = (key: keyof typeof chapters, en: string, translated: string) => ({
    ...page(key, en, translated),
    collapsed: true,
    items: chapters[key].map(topic => page(key + '/' + topic.slug, topic.en, topic.ru)),
  })
  const touchscreen = section('interface', 'Touchscreen tour', 'Обзор интерфейса')
  const compare = page('compare', 'Why Local Air?', 'Почему Local Air')
  const install = page('install', 'USB installation', 'Установка по USB')
  const guide = page('guide', 'First steps', 'Первый запуск')
  const help = page('troubleshooting', 'Troubleshooting', 'Решение проблем')
  return {
    nav: [docs, compare, install, page('guide', 'Guide', 'Руководство')],
    sidebar: [
      {
        text: ru ? 'Начало работы' : 'Getting started',
        items: [docs, compare, touchscreen, install, guide],
      },
      {
        text: ru ? 'Использование' : 'Using your monitor',
        items: [
          page('sensors', 'Sensors and history', 'Датчики и история'),
          page('web', 'Web panel', 'Веб-панель'),
          section('mqtt', 'MQTT and Home Assistant', 'MQTT и Home Assistant'),
        ],
      },
      {
        text: ru ? 'Обслуживание' : 'Maintenance',
        items: [
          page('backup', 'Backup and restore', 'Копии и восстановление'),
          page('ota', 'Wi-Fi updates', 'Обновления по Wi-Fi'),
          help,
        ],
      },
      {
        text: ru ? 'Разработка' : 'Development',
        items: [
          section('reference', 'HTTP API', 'HTTP API'),
          page('build', 'Build from source', 'Сборка из исходников'),
          page('signing', 'Sign an update', 'Подпись обновления'),
        ],
      },
    ],
    outline: { level: [2, 3], label: ru ? 'На этой странице' : 'On this page' },
    footer: { message: ru ? 'Независимый проект для Qingping CGS1.' : 'An independent project for the Qingping CGS1.' },
    notFound: ru
      ? { title: 'Страница не найдена', quote: 'Найдите нужную тему через поиск или откройте руководство.', linkLabel: 'На главную', linkText: 'На главную' }
      : { title: 'Page not found', quote: 'Search for a topic or browse the documentation.', linkText: 'Browse the guides' },
    ...(ru && {
      docFooter: { prev: 'Назад', next: 'Далее' },
      returnToTopLabel: 'К началу',
      sidebarMenuLabel: 'Разделы',
      darkModeSwitchLabel: 'Оформление',
      darkModeSwitchTitle: 'Включить тёмную тему',
      lightModeSwitchTitle: 'Включить светлую тему',
      langMenuLabel: 'Выбрать язык',
      skipToContentLabel: 'Перейти к содержимому',
      externalLinkIcon: true,
    }),
  }
}

export default defineConfig({
  title: 'Local Air',
  lang: 'en',
  appearance: 'dark',
  base,
  head: [['link', { rel: 'icon', type: 'image/svg+xml', href: base + 'favicon.svg' }]],
  srcDir: 'content',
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
      label: 'English', lang: 'en',
      description: 'Install, operate and maintain Local Air on the Qingping CGS1 air monitor.',
      themeConfig: navigation(false),
    },
    ru: {
      label: 'Русский', lang: 'ru-RU',
      description: 'Установка, настройка и обслуживание Local Air на мониторе воздуха Qingping CGS1.',
      themeConfig: navigation(true),
    },
  },
  themeConfig: {
    siteTitle: 'CGS1 <small>Local Air</small>',
    socialLinks: [{ icon: 'github', link: repository }],
    search: {
      provider: 'local',
      options: {
        locales: {
          ru: {
            translations: {
              button: { buttonText: 'Поиск', buttonAriaLabel: 'Поиск по документации' },
              modal: {
                displayDetails: 'Показать подробности',
                resetButtonTitle: 'Очистить запрос',
                backButtonTitle: 'Назад',
                noResultsText: 'Ничего не найдено',
                footer: {
                  selectText: 'выбрать', selectKeyAriaLabel: 'Ввод',
                  navigateText: 'перейти', navigateUpKeyAriaLabel: 'Вверх', navigateDownKeyAriaLabel: 'Вниз',
                  closeText: 'закрыть', closeKeyAriaLabel: 'Выход',
                },
              },
            },
          },
        },
      },
    },
  },
})
