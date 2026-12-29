import { LayoutGrid, ChartNoAxesColumn, Monitor, Settings } from '@lucide/vue';
import { createRouter, createWebHistory } from 'vue-router';

import OverviewView from './components/OverviewView.vue';
import ScreenView from './components/ScreenView.vue';
import SettingsView from './components/SettingsView.vue';
import { groups } from './groups';
import { sections } from './sections';
export const mainPages = [
  { name: 'overview', component: OverviewView, icon: LayoutGrid, label: 'WebOverview' },
  { name: 'history', component: OverviewView, icon: ChartNoAxesColumn, label: 'History' },
  { name: 'screen', component: ScreenView, icon: Monitor, label: 'Screen' },
  { name: 'settings', component: SettingsView, icon: Settings, label: 'Settings' },
];
const pages = [...mainPages, ...sections];
export const router = createRouter({
  history: createWebHistory(),
  routes: [
    ...pages.map(({ name, component }) => ({ name, path: '/' + name, component })),
    ...Object.keys(groups).map((name) => ({
      name,
      path: '/' + name,
      props: { group: name },
      component: sections.find((s) => s.name === name.split('/')[0])!.component,
    })),
    {
      path: '/:pathMatch(.*)*',
      redirect: (to) => ({
        hash: '',
        params: {},
        name: pages.find((p) => p.name === to.hash.slice(1).replace(/^\//, ''))?.name ?? 'overview',
      }),
    },
  ],
  scrollBehavior: (_, __, position) => position ?? { top: 0 },
});
