const skies = import.meta.glob<string>('../assets/weather/*.svg', {
  eager: true,
  query: '?inline',
  import: 'default',
});
export const weatherIcon = (sky?: string | null) =>
  sky ? skies['../assets/weather/' + sky + '.svg'] : undefined;
