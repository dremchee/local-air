import { request } from './api.mjs';

// Password fields need their labels as soon as custom elements are registered.
// Keep the startup spinner visible through a transient connection failure.
async function initialLanguage() {
  let delay = 1000;
  for (;;) {
    try {
      return await request('locale');
    } catch {
      await new Promise((resolve) => setTimeout(resolve, delay));
      delay = Math.min(delay * 2, 30000);
    }
  }
}

export let language = await initialLanguage();
export function options(name, items) {
  const select = document.querySelector(`select[name="${name}"]`);
  const current = select.value;
  select.replaceChildren(...items.map(([id, text]) => new Option(text, id)));
  select.value = current;
}
export function updateLanguage(next, regional) {
  language = next;
  const { locale, words, zones } = next;
  options(
    'zone',
    zones.map(([id, text]) => [id, `${text} · ${id}`]),
  );
  options(
    'weather_kind',
    next.weatherProviders.map(({ kind, label }) => [kind, label]),
  );
  locationOptions(regional);
  document.documentElement.lang = locale;
  document.title = `Local Air · ${words.Settings}`;
  for (const field of document.querySelectorAll('cgs-password')) field.syncLabel();
  for (const opt of document.querySelectorAll('select[name$="_min"] option')) {
    opt.textContent = opt.value === '99999' ? words.Never : `${opt.value} ${words.MinuteShort}`;
  }
}

export function locationOptions(regional) {
  const { locale, words, zones, cities } = language;
  const place = regional?.place;
  const catalogue = zones.filter(
    ([id], index) => cities.includes(index) || (!place && id === regional?.location),
  );
  options('location', [
    ['', words.LocationUnset],
    ...(place ? [['selected-place', place[1]]] : []),
    ...catalogue.sort((a, b) => a[1].localeCompare(b[1], locale)),
  ]);
}
