# Local Air documentation

[English](docs.md) · [Russian](ru/docs.md) · [Compare with stock](compare.md) · [Compare with stock (Russian)](ru/compare.md)

VitePress serves the product pages at `/` and `/ru/`. The documentation starts at `/docs` and `/ru/docs`. Edit each article and its translation together. Use the same filename and explicit section IDs, for example `## History {#history}`, so the language menu keeps the current section. Use relative links inside articles. The website builds separately from the monitor’s web panel.

## Development

Use Node.js 24 and npm from the repository root. Run the development server and production preview separately.

```sh
npm ci --prefix site
npm test --prefix site
npm run dev --prefix site
npm run build --prefix site
npm run preview --prefix site
```

Publish only `site/.vitepress/dist`. For hosting under a subdirectory, set `SITE_BASE` with both leading and trailing slashes.

```sh
SITE_BASE=/local-air/ npm run build --prefix site
```
