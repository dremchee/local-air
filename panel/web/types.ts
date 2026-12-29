type Pair = [string, string];
export interface Language {
  locale: string;
  words: Record<string, string>;
  zones: Pair[];
  cities: number[];
  weatherProviders: { kind: string; label: string; keyed?: boolean; currentOnly?: boolean; city?: boolean }[];
  effects: string[];
  pm25Intervals: string[];
  saverDelays: number[];
  saverClocks: Pair[];
  saverGrids: Pair[];
  defaultGrid: string;
  clockDigits: number[][];
  sleepSeconds: [string, number | null][];
  delaySeconds: [string, number | null][];
  saverSleep: Pair[];
  fullClockDelays: Pair[];
  defaultFullClock: string;
  offDelays: number[];
  limits: number[];
  sensors: SensorInfo[];
}
/** A card's sensor, from the panel's sensor registry. */
export interface SensorInfo {
  key: 'pm25' | 'tvoc' | 'co2' | 'temperature' | 'humidity';
  name: string;
  unit: string;
  offsetUnit: string;
  offsetLimit: number;
  percentOffset: boolean;
}
export interface Mqtt {
  revision: string;
  enabled: boolean;
  host: string;
  port: number;
  suffix: string;
  format: 'local_air' | 'qingping';
  discovery: boolean;
  username: string;
  has_password: boolean;
}
export interface Health {
  locale: string;
  source: string | null;
  demo: boolean;
  connected: boolean | null;
  error: boolean;
  pending: boolean;
  revision: string | null;
  report: boolean;
}
interface Dial {
  hide_weather: boolean;
  hidden: boolean[];
}
export interface SaverOptions {
  grid?: string;
  clock: 'always' | 'wake' | 'never';
  date?: boolean;
  full_clock_delay?: string;
  weather: boolean;
  reading: number | null;
  changes: boolean;
  shadow: boolean;
  sleep: 'one' | 'two' | 'five' | 'never';
  analog: Dial;
  flip: Dial;
}
export interface Display {
  effect: number;
  wrap: boolean;
  saver: number | null;
  saver_options: SaverOptions;
  hidden_cards: boolean[];
  night: boolean;
  from: number;
  to: number;
  automatic: boolean;
  manual: number;
  percent: boolean;
  saver_min: number;
  adapter_min: number;
  battery_min: number;
  units: { china: boolean; fahrenheit: boolean; tvoc: 'Ppb' | 'Ppm' | 'MgM3' };
}
export interface Regional {
  locale: string;
  location: string | null;
  place?: [number, string];
  zone: string;
  h24: boolean;
  automatic: boolean;
  correction: number;
}
export interface Sensors {
  hidden_cards: boolean[];
  night: boolean;
  interval: number;
  own_night: boolean;
  from: number;
  to: number;
  abc: boolean | null;
  pm25: boolean;
  offsets: { milli: number; percent: boolean }[];
}
export interface Network {
  ssid: string;
  security: string;
  label: string;
  connected: boolean;
  away: boolean;
  saved: boolean;
  supported: boolean;
}
export interface Sample {
  raw: number | null;
  age: number | null;
  polls: number | null;
  failures: number | null;
}
export interface Info {
  calibration: { co2: string | null; tvoc: string | null };
  outside: { sky: string | null; temp: string; city: string; aqi: number | null } | null;
  locale: string;
  languages: Pair[];
  local: string | null;
  second: number;
  pm25: boolean;
  samples: Sample[];
  about: Pair[];
  panelVersion: string;
  versions: Pair | null;
  trial: boolean;
  recover: boolean;
  check: string;
  canCheck: boolean;
  checking: boolean;
  report: string | null;
  sending: boolean;
  networks: Network[];
  wifiBusy: boolean;
  wifiError: string | null;
  readOnly: boolean;
}
export interface Reading {
  display: string | null;
  unit: string;
  label: string;
  active: number | null;
  bands: [string | null, string, string][];
}
export interface Weather {
  revision: string;
  kind: string;
  fields: Record<'temperature' | 'sky' | 'aqi' | 'uv' | 'name', string>;
  saved: string[];
  city: string | null;
}
export interface Settings {
  display: Display;
  regional: Regional;
  sensors: Sensors;
  mqtt: Mqtt | null;
  info: Info;
  time: { servers: string[]; defaults: string[] };
  weather: Weather;
}
export type Period = '24h' | '30d';
type Point = [string, number, string];
export type Slot = [string, string, Point?, Point?];
export type Series = {
  pending?: false;
  window: Period;
  sensor: string;
  slots: Slot[];
  unit: string;
  next_ms: number;
};
export type OtaState = 'disabled' | 'idle' | 'ready' | 'pending' | 'trial' | 'installed' | 'rollback';
export interface OtaStatus {
  enabled: boolean;
  state: OtaState;
  version: string;
  notes: string;
  sequence: number;
}
export type OnlineResult =
  | 'available'
  | ''
  | 'current'
  | 'staged'
  | 'downloaded'
  | 'busy'
  | 'network'
  | 'invalid'
  | 'storage';
export interface OnlineStatus {
  downloading: boolean;
  downloadFailed: boolean;
  offer: { sequence: number; version: string; notes: string } | null;
  enabled: boolean;
  checking: boolean;
  checked: number;
  result: OnlineResult;
  sequence: number;
}
export interface Diagnostics {
  uptimeSeconds: number | null;
  freeKiB: number | null;
  memoryKiB: number | null;
  batteryPercent: number | null;
  charging: boolean | null;
  renderer: string;
  displayHeld: boolean;
  cycles: number | null;
  journalKiB: number | null;
}
export interface Maintenance {
  ota: OtaStatus;
  online: OnlineStatus;
  diagnostics: Diagnostics;
  backup: boolean;
  updatesOnBattery: boolean;
}
export interface Forecast {
  city: string;
  uv: number | null;
  hourly: { time: string; sky: string | null; temp: number; aqi: number | null }[];
  daily: {
    date: string;
    sky: string | null;
    low: number;
    high: number;
    aqiMin: number | null;
    aqiMax: number | null;
  }[];
}
export interface Resources {
  history: (number | null)[];
  cores: (number | null)[];
  capacities: ({ free: number; total: number; available: boolean } | null)[];
  processes: { name: string; cpu: number | null; mib: number }[] | null;
}
export type Responses = {
  forecast: Forecast | null;
  resources: Resources;
  'resources/processes': Resources;
  locale: Language;
  session: { signed_in: boolean; initial: boolean };
  login: unknown;
  logout: unknown;
  password: unknown;
  settings: Settings;
  info: Info;
  samples: { calibration: Info['calibration']; locale: string; readings: Reading[]; samples: Sample[] };
  status: Health;
  mqtt: { mqtt: Mqtt; synced: boolean };
  display: { display: Display };
  sensors: { sensors: Sensors };
  regional: { regional: Regional; info?: Info; weather?: Weather; review?: boolean };
  time: { time: Settings['time'] };
  weather: { ticket: string };
  'weather/result': { pending: true } | { pending: false; weather: Weather };
  calibration: Info;
  preview: Info;
  report: Info;
  wifi: Info;
  verify: Info;
  maintenance: Maintenance;
  'ota/install': { ok: true };
  'ota/online': OnlineStatus;
  'ota/check': { ok: true };
  'ota/download': { ok: true };
  reset: unknown;
  stop: unknown;
} & Record<`history/${Period}/all`, { pending?: false; charts: Series[] } | { pending: true }> &
  Record<`history/${Period}/${SensorInfo['key']}`, Series | { pending: true }>;
