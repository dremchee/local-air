// Keep the original single-page anchors for bookmarked links.
export const tour = [
  {
    slug: 'navigation', sections: ['home', 'navigation'],
  },
  {
    slug: 'history', sections: ['history', 'selection'],
  },
  {
    slug: 'readings', sections: ['details', 'pm25', 'comfort'],
  },
  {
    slug: 'settings', sections: ['quick-controls', 'settings', 'home-readings', 'offsets'],
  },
  {
    slug: 'weather', sections: ['weather'],
  },
  {
    slug: 'display', sections: ['display', 'night'],
  },
  {
    slug: 'setup', sections: ['setup', 'keyboard'],
  },
  {
    slug: 'diagnostics', sections: ['local-settings'],
  },
] as const
