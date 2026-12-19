# Local Air documentation

[Website](https://dremchee.github.io/local-air/) · [English documentation](https://dremchee.github.io/local-air/docs) · [Russian documentation](https://dremchee.github.io/local-air/ru/docs)

VitePress serves the product pages at `/` and `/ru/`. The documentation starts at `/docs` and `/ru/docs`. English pages live in `content/`, Russian translations in `content/ru/` and shared static files in `content/public/`. VitePress uses `content/` as its source directory, so the folder name stays out of published URLs.

Edit each article and its translation together. Use the same filename and explicit section IDs, for example `## History {#history}`, so the language menu keeps the current section. Use relative links inside articles. The website builds separately from the monitor’s web panel.

## UI translations

Edit matching files under [locales/en](.vitepress/theme/locales/en/) and [locales/ru](.vitepress/theme/locales/ru/). The `navigation` dictionaries cover VitePress menus and search, `docs` covers the manual, chapters and media controls, `promo` covers the landing page and hardware callouts, `guides` covers the audience pages and `usb` covers installation and backups. Keep routes, anchors and 3D positions in code. The interactive home guide follows the page language. The 3D product render keeps its English display.

Use `useCopy(en, ru)` from `theme/locales` for component text. The site tests compare every dictionary pair and check that all chapter titles and tour summaries exist.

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
SITE_BASE=/local-air/ npm run build --prefix site
```

## Browser USB installer

For a complete local preview, stage the pinned CGS1 files before starting VitePress. From the repository root with Rust, Python 3 and curl available, run the following commands.

```sh
mkdir -p tools/target
curl -fsSL -o tools/target/preview.zip https://github.com/dremchee/local-air/releases/download/v0.1.0-preview.1/local-air-macos-arm64.zip
python3 tools/web-usb.py tools/target/preview.zip
CI=true npm test --prefix site
```

The staging script verifies and extracts device files without running the archive. Generated files under `site/content/public/usb/` stay out of Git. A docs-only build can omit them. The wizard then stops before opening USB and the release integrity test is skipped locally. CI requires the signed plan and every pinned file. See [release preparation](../docs/RELEASE.md) for signing and device tests.
