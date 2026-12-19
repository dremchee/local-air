# Local Air documentation

[Website](https://dremchee.github.io/local-qp-cgs1/) · [English documentation](https://dremchee.github.io/local-qp-cgs1/docs.html) · [Russian documentation](https://dremchee.github.io/local-qp-cgs1/ru/docs.html)

VitePress serves the product pages at `/` and `/ru/`. The documentation starts at `/docs` and `/ru/docs`. English pages live in `content/`, Russian translations in `content/ru/` and shared static files in `content/public/`. VitePress uses `content/` as its source directory, so the folder name stays out of published URLs.

Edit each article and its translation together. Use the same filename and explicit section IDs, for example `## History {#history}`, so the language menu keeps the current section. Use relative links inside articles. The website builds separately from the monitor’s web panel.

## Development

Use Node.js 24 and npm from the repository root. Run the development server and production preview separately.

```sh
npm ci --prefix site
npm test --prefix site
npm run dev --prefix site
npm run build --prefix site
npm run preview --prefix site
```

The [GitHub Actions workflow](../.github/workflows/pre-release.yml) tests and builds the site on pull requests. Pushes to `main` and manual runs on `main` also deploy `site/.vitepress/dist` to GitHub Pages. To reproduce the project path locally, set `SITE_BASE` with both leading and trailing slashes.

```sh
SITE_BASE=/local-qp-cgs1/ npm run build --prefix site
```
