# Сайт документации Local Air

VitePress размещён отдельно от встроенного Vue-интерфейса прибора. Для сборки нужны Node.js 24 и npm.

Запустите из корня репозитория следующие команды.

```sh
npm ci --prefix site
npm test --prefix site
npm run dev --prefix site
npm run build --prefix site
npm run preview --prefix site
```

Для статического хостинга в подкаталоге укажите `SITE_BASE` с начальным и конечным слешем при сборке.

```sh
SITE_BASE=/local-air/ npm run build --prefix site
```

Публикуется только содержимое `.vitepress/dist`. Сайт не содержит приватных резервных копий, сборок устройства и учётных данных. Ссылки на исходную документацию используют пути относительно корня репозитория.
