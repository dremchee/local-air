import { SunDim, Cloud, Cpu, Globe, MapPin, Wifi, Settings, ShieldCheck } from '@lucide/vue';

import AccountView from './components/AccountView.vue';
import DisplayView from './components/DisplayView.vue';
import LocationView from './components/LocationView.vue';
import MqttView from './components/MqttView.vue';
import RegionalView from './components/RegionalView.vue';
import SensorsView from './components/SensorsView.vue';
import SystemView from './components/SystemView.vue';
import WifiView from './components/WifiView.vue';
export const sections = [
  {
    name: 'sensors',
    component: SensorsView,
    icon: Cpu,
    label: 'Sensors',
    hint: 'WebSensorHint',
    color: '#6cdee9',
  },
  {
    name: 'display',
    component: DisplayView,
    icon: SunDim,
    label: 'WebDisplay',
    hint: 'WebDisplayHint',
    color: '#ffc365',
  },
  { name: 'wifi', component: WifiView, icon: Wifi, label: 'Wi-Fi', hint: 'WebWifiHint', color: '#75c5fa' },
  {
    name: 'mqtt',
    component: MqttView,
    icon: Cloud,
    label: 'LocalMqtt',
    hint: 'WebMqttHint',
    color: '#b7a3ff',
  },
  {
    name: 'regional',
    component: RegionalView,
    icon: Globe,
    label: 'WebRegional',
    hint: 'WebRegionalHint',
    color: '#75c5fa',
  },
  {
    name: 'location',
    component: LocationView,
    icon: MapPin,
    label: 'Location',
    hint: 'WebLocationHint',
    color: '#67e4b2',
  },
  {
    name: 'system',
    component: SystemView,
    icon: Settings,
    label: 'System',
    hint: 'WebSystemHint',
    color: '#aab3b5',
  },
  {
    name: 'account',
    component: AccountView,
    icon: ShieldCheck,
    label: 'WebAccessTab',
    hint: 'WebAccountHint',
    color: '#b7a3ff',
  },
];
