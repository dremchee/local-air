# Local Air documentation · Документация Local Air

[English](docs.md) · [Русский](ru/docs.md) · [Compare with stock](compare.md) · [Сравнение со штатной прошивкой](ru/compare.md)

VitePress serves the product pages at `/` and `/ru/`. The documentation starts at `/docs` and `/ru/docs`. Edit each article and its translation together. Use the same filename and explicit section IDs, for example `## History {#history}`, so the language menu keeps the current section. Use relative links inside articles. The website builds separately from the monitor’s web panel.

Страницы продукта открываются по адресам `/` и `/ru/`. Главные страницы документации находятся по адресам `/docs` и `/ru/docs`. Обновляйте обе версии статьи вместе. Сохраните одинаковые имена файлов и идентификаторы разделов, например `## История {#history}`. Тогда при смене языка читатель останется в том же разделе. Внутри статей используйте относительные ссылки. Сайт собирается отдельно от веб-панели прибора.

## Development · Разработка

Use Node.js 24 and npm from the repository root. Run the development server and production preview separately.

Используйте Node.js 24 и npm. Запускайте команды из корня репозитория. Сервер разработки и просмотр готовой сборки запускайте по отдельности.

```sh
npm ci --prefix site
npm test --prefix site
npm run dev --prefix site
npm run build --prefix site
npm run preview --prefix site
```

Publish only `site/.vitepress/dist`. For hosting under a subdirectory, set `SITE_BASE` with both slashes.

Публикуйте только `site/.vitepress/dist`. Для размещения в подкаталоге задайте `SITE_BASE` с начальным и конечным слешем.

```sh
SITE_BASE=/local-air/ npm run build --prefix site
```
