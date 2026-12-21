import { Wind, Cloud, Monitor, Cpu, Globe, MapPin, Wifi, Settings, ShieldCheck, Puzzle } from '@lucide/vue';
import { createRouter, createWebHistory } from 'vue-router';

import AccountView from './components/AccountView.vue';
import AddonsView from './components/AddonsView.vue';
import DisplayView from './components/DisplayView.vue';
import LocationView from './components/LocationView.vue';
import MqttView from './components/MqttView.vue';
import OverviewView from './components/OverviewView.vue';
import RegionalView from './components/RegionalView.vue';
import SensorsView from './components/SensorsView.vue';
import SystemView from './components/SystemView.vue';
import WifiView from './components/WifiView.vue';

export const pages = [
  { name: 'overview', component: OverviewView, icon: Wind, label: 'WebOverview' },
  { name: 'mqtt', component: MqttView, icon: Cloud, label: 'MQTT' },
  { name: 'display', component: DisplayView, icon: Monitor, label: 'Screen' },
  { name: 'sensors', component: SensorsView, icon: Cpu, label: 'Sensors' },
  { name: 'regional', component: RegionalView, icon: Globe, label: 'Region' },
  { name: 'location', component: LocationView, icon: MapPin, label: 'Location' },
  { name: 'wifi', component: WifiView, icon: Wifi, label: 'Wi-Fi' },
  { name: 'addons', component: AddonsView, icon: Puzzle, label: 'Addons' },
  { name: 'system', component: SystemView, icon: Settings, label: 'System' },
  { name: 'account', component: AccountView, icon: ShieldCheck, label: 'WebAccessTab' },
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
