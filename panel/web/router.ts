import { createRouter, createWebHistory } from 'vue-router';

import AccountView from './components/AccountView.vue';
import DisplayView from './components/DisplayView.vue';
import LocationView from './components/LocationView.vue';
import MqttView from './components/MqttView.vue';
import OverviewView from './components/OverviewView.vue';
import RegionalView from './components/RegionalView.vue';
import SensorsView from './components/SensorsView.vue';
import SystemView from './components/SystemView.vue';
import WifiView from './components/WifiView.vue';

export const pages = [
  { name: 'overview', component: OverviewView, icon: 'icon-air', label: 'WebOverview' },
  { name: 'mqtt', component: MqttView, icon: 'cloud', label: 'MQTT' },
  { name: 'display', component: DisplayView, icon: 'screen', label: 'Screen' },
  { name: 'sensors', component: SensorsView, icon: 'icon-sensors', label: 'Sensors' },
  { name: 'regional', component: RegionalView, icon: 'icon-regional', label: 'Region' },
  { name: 'location', component: LocationView, icon: 'icon-location', label: 'Location' },
  { name: 'wifi', component: WifiView, icon: 'icon-wifi', label: 'Wi-Fi' },
  { name: 'system', component: SystemView, icon: 'icon-system', label: 'System' },
  { name: 'account', component: AccountView, icon: 'guard', label: 'WebAccessTab' },
] as const;
export const router = createRouter({
  history: createWebHistory(),
  routes: [
    ...pages.map(({ name, component }) => ({ name, path: '/' + name, component })),
    {
      path: '/:pathMatch(.*)*',
      redirect: (to) => ({
        hash: '',
        params: {},
        name: pages.find((p) => p.name === to.hash.slice(1).replace(/^\//, ''))?.name ?? 'overview',
      }),
    },
  ],
  scrollBehavior: () => ({ top: 0 }),
});
