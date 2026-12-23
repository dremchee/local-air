# Local Air documentation

[Website](https://dremchee.github.io/local-air/) · [English documentation](https://dremchee.github.io/local-air/docs) · [Russian documentation](https://dremchee.github.io/local-air/ru/docs)

VitePress opens the USB installation wizard at `/` and `/ru/`. The previous `/setup` and `/ru/setup` bookmarks include the same wizard. The documentation starts at `/docs` and `/ru/docs`. English pages live in `content/`, Russian translations in `content/ru/` and shared static files in `content/public/`. VitePress uses `content/` as its source directory, so the folder name stays out of published URLs.

Edit each article and its translation together. Use the same filename and explicit section IDs, for example `## History {#history}`, so the language menu keeps the current section. Use relative links inside articles. The website builds separately from the monitor’s web panel.

## UI translations

Edit matching files under [locales/en](.vitepress/theme/locales/en/) and [locales/ru](.vitepress/theme/locales/ru/). The `navigation` dictionaries cover menus and search, `docs` covers the manual and media controls, `setup` covers the wizard and `usb` covers installation and backups. The monitor illustration uses English screen labels and the sample readings in `promo`.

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

[Deploy the site](../.github/workflows/site.yml) tests and builds the site and publishes `site/.vitepress/dist` to GitHub Pages. Start it after pushing changes of the texts to `main`. It builds no firmware. On another branch it only tests and builds.

```sh
gh workflow run site.yml
```

To reproduce the project path locally, set `SITE_BASE` with both leading and trailing slashes.

```sh
SITE_BASE=/local-air/ npm run build --prefix site
```

## Browser USB installer

For a complete local preview, unpack the latest release files before starting VitePress. From the repository root, run the following commands.

```sh
mkdir -p site/content/public/usb
curl -fsSL https://github.com/dremchee/local-air/releases/latest/download/local-air-cgs1-usb.tar | tar -x -C site/content/public/usb
curl -fsSL --range 0-4171 --max-filesize 4172 https://github.com/dremchee/local-air/releases/latest/download/local-air-cgs1.lair -o site/content/public/usb/header
CI=true npm test --prefix site
```

The release workflow builds and signs these files. Its last job starts the site workflow, so a new release reaches the site without manual steps. Generated files under `site/content/public/usb/` stay out of Git. A docs-only build can omit them. The wizard then stops before opening USB and the release integrity test is skipped locally. CI requires the signed plan and every file it lists. See [release preparation](../docs/RELEASE.md) for signing and device tests.

The wizard shows the version from the signed USB plan. For the initial HTML, the build also checks that the signed update header matches the plan. The browser checks the plan again when the wizard opens.
