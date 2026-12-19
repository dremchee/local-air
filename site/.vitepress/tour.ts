// Keep the original single-page anchors for bookmarked links.
export const tour = [
  {
    slug: 'navigation', sections: ['home', 'navigation'],
    en: 'Home and gestures', ru: 'Главный экран и жесты',
    summary: 'Sensor cards, swipes and transitions',
    summaryRu: 'Карточки, свайпы и эффекты переходов',
  },
  {
    slug: 'history', sections: ['history', 'selection'],
    en: 'History charts', ru: 'Графики истории',
    summary: '24 hours, 30 days and missing readings',
    summaryRu: 'Сутки, месяц и пропуски в измерениях',
  },
  {
    slug: 'readings', sections: ['details', 'pm25', 'comfort'],
    en: 'Reading details', ru: 'О показаниях',
    summary: 'Colour scales, PM2.5 and comfort',
    summaryRu: 'Цветовые шкалы, PM2.5 и зона комфорта',
  },
  {
    slug: 'settings', sections: ['quick-controls', 'settings', 'offsets'],
    en: 'Controls and settings', ru: 'Управление и настройки',
    summary: 'Quick controls, menu and sensor offsets',
    summaryRu: 'Быстрый доступ, меню и поправки датчиков',
  },
  {
    slug: 'weather', sections: ['weather'],
    en: 'Clock and weather', ru: 'Часы и погода',
    summary: 'Outdoor conditions, forecasts and AQI',
    summaryRu: 'Погода за окном, прогноз и индекс AQI',
  },
  {
    slug: 'display', sections: ['display', 'night'],
    en: 'Display and power', ru: 'Экран и питание',
    summary: 'Screen savers, timeouts and night mode',
    summaryRu: 'Заставки, отключение экрана и ночной режим',
  },
  {
    slug: 'setup', sections: ['setup', 'keyboard'],
    en: 'Language and input', ru: 'Язык и ввод',
    summary: 'First setup and keyboard layouts',
    summaryRu: 'Первый запуск и смена раскладки',
  },
  {
    slug: 'diagnostics', sections: ['local-settings'],
    en: 'Network and diagnostics', ru: 'Сеть и диагностика',
    summary: 'Wi-Fi, MQTT and sensor checks',
    summaryRu: 'Wi-Fi, MQTT и проверка датчиков',
  },
]
