import { defineConfig, type DefaultTheme } from 'vitepress'
import { tour } from './tour'

const base = process.env.SITE_BASE || '/'
if (!base.startsWith('/') || !base.endsWith('/')) {
  throw new Error('SITE_BASE must begin and end with /')
}

function navigation(ru: boolean): DefaultTheme.Config {
  const prefix = ru ? '/ru/' : '/'
  const page = (path: string, en: string, translated: string) => ({
    link: prefix + path, text: ru ? translated : en,
  })
  const touchscreen = {
    ...page('interface', 'Touchscreen tour', 'Обзор интерфейса'),
    collapsed: true,
    items: tour.map(topic => page('interface/' + topic.slug, topic.en, topic.ru)),
  }
  const compare = page('compare', 'Why Local Air?', 'Почему Local Air')
  const install = page('install', 'USB installation', 'Установка по USB')
  const guide = page('guide', 'First steps', 'Первый запуск')
  const help = page('troubleshooting', 'Troubleshooting', 'Решение проблем')
  return {
    nav: [compare, install, page('guide', 'Guide', 'Руководство')],
    sidebar: [
      {
        text: ru ? 'Начало работы' : 'Getting started',
        items: [compare, touchscreen, install, guide],
      },
      {
        text: ru ? 'Использование' : 'Using your monitor',
        items: [
          page('sensors', 'Sensors and history', 'Датчики и история'),
          page('web', 'Web panel', 'Веб-панель'),
          page('mqtt', 'MQTT and Home Assistant', 'MQTT и Home Assistant'),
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
          page('reference', 'HTTP API', 'HTTP API'),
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
  base,
  head: [['link', { rel: 'icon', type: 'image/svg+xml', href: base + 'favicon.svg' }]],
  srcExclude: ['README.md'],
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
    logo: '/favicon.svg',
    siteTitle: 'Local Air',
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
