import { tour } from './tour.ts'

// The same chapter list drives the sidebar and redirects from the old long pages.
export const chapters = {
  interface: tour,
  mqtt: [
    {
      slug: 'home-assistant',
      sections: ['home-assistant-discovery', 'manual-home-assistant-sensor'],
    },
    {
      slug: 'messages',
      sections: ['local-message-format', 'observe-a-broker'],
    },
    {
      slug: 'qingping',
      sections: ['qingping-compatibility-format'],
    },
  ],
  sdk: [
    {
      slug: 'simulator',
      sections: ['window', 'reload', 'states', 'logs'],
    },
    {
      slug: 'json',
      sections: ['manifest', 'screens', 'settings', 'quick', 'limits'],
    },
    {
      slug: 'lua',
      sections: ['start', 'first-screen', 'layout', 'limit', 'draw', 'tap', 'program', 'state'],
    },
    {
      slug: 'lua-api',
      sections: [
        'library', 'lua-manifest', 'order', 'screen', 'ctx', 'values', 'components', 'canvas',
        'lua-settings', 'lua-quick', 'on', 'navigation', 'other', 'lua-limits',
      ],
    },
    {
      slug: 'publish',
      sections: ['check', 'pack', 'install-device', 'commands', 'problems'],
    },
  ],
  reference: [
    {
      slug: 'collector',
      sections: ['local-collector', 'collector-endpoints', 'snapshot-fields', 'history', 'collector-errors'],
    },
    {
      slug: 'web-api',
      sections: ['web-api-authentication', 'read-only-web-endpoints', 'browser-console-examples'],
    },
    {
      slug: 'maintenance',
      sections: ['maintenance-and-updates', 'other-commands', 'web-api-errors'],
    },
  ],
} as const
