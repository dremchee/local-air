import type { connectAdb } from './adb.ts'
import { key } from './usb-pin.ts'

type Session = Awaited<ReturnType<typeof connectAdb>>
type Variant = Record<'original' | 'manifest' | 'launcher' | 'fresh' | 'reuse' | 'publish' |
  'temporary' | 'arm' | 'verify', string> & {
  activate?: string
  restart?: string
  restartKept?: string
  restore?: string | null
  ota?: Record<'dispatcher' | 'watch' | 'bootstrap' | 'commit', string> | null
}
type Plan = {
  on_device?: boolean
  version: string
  key: string | null
  ota_cleanup?: string
  variants: Record<string, Variant>
  assets: { name: string; hash: string; size: number }[]
  reserve: number
  co2_types?: number[]
  co2?: string
  hardware: string
  state: string
  ram: string
  allocate: string
  cleanup: string
  sample?: string
  history?: string
  reports?: string[]
}
const encode = (s: string) => new TextEncoder().encode(s)
const decode = (bytes: Uint8Array) => new TextDecoder('utf-8', { fatal: true }).decode(bytes)
const binary = (s: string) => Uint8Array.from(atob(s), c => c.charCodeAt(0))
export async function sha(bytes: Uint8Array) {
  const hash = await crypto.subtle.digest('SHA-256', new Uint8Array(bytes))
  return Array.from(new Uint8Array(hash), n => n.toString(16).padStart(2, '0')).join('')
}

export function requireCheck(ok: unknown, code = 'CHECK'): asserts ok {
  if (!ok) throw new Error(code)
}

export async function verifyPlan(bytes: Uint8Array, signature: Uint8Array): Promise<Plan> {
  const pub = await crypto.subtle.importKey('spki', binary(key), 'Ed25519', false, ['verify'])
  const signed = new Uint8Array(8 + bytes.byteLength)
  signed.set(new TextEncoder().encode('LAIRUSB1'))
  signed.set(bytes, 8)
  requireCheck(await crypto.subtle.verify('Ed25519', pub, new Uint8Array(signature), signed), 'SIGNATURE')
  const plan: Plan = JSON.parse(decode(bytes))
  if (plan.on_device && plan.key !== null) requireCheck(plan.key === pinnedKey(), 'SIGNATURE')
  return plan
}

export type Stage = 'checking' | 'download' | 'upload' | 'publish' | 'arm' | 'verify' | 'activate' | 'ota' | 'restart' | 'restore'
type Progress = (stage: Stage, percent?: number) => void
type State = 'fresh' | 'reuse' | 'trial' | 'armed' | 'kept'
type Load = (name: string) => Promise<Uint8Array>

export async function readPlan(load: Load) {
  const bytes = await load('plan.json')
  const signature = await load('plan.sig')
  try {
    return await verifyPlan(bytes, signature)
  } catch {
    throw new Error('SIGNATURE')
  }
}

// All scripts are signed. Only verified hashes, generated integers and tightly
// constrained mktemp paths may be substituted into a shell command.
export async function inspect(adb: Session, plan: Plan) {
  const app = await adb.checked(plan.hardware)
  requireCheck(Object.hasOwn(plan.variants, app), 'ADB_UNKNOWN')
  const profile = plan.variants[app]
  const status = await adb.checked(plan.state)
  const work = /^\/tmp\/air-station\.[a-zA-Z0-9]{6}$/.test(status) ? status : ''
  const state = (work ? 'trial' : status) as State
  requireCheck(work || ['fresh', 'reuse', 'kept', 'armed'].includes(status))
  const original = await adb.startup(!['fresh', 'reuse'].includes(state))
  requireCheck(await sha(original) === profile.original, 'ADB_UNKNOWN')
  const stock = decode(original).replace(/^#!\/bin\/sh\n/, '')
  const launcher = encode(profile.launcher.replace('@STOCK@', () => stock))
  const manifest = encode(profile.manifest)
  const hash = await sha(launcher)
  const size = plan.assets.reduce((n, file) => n + file.size, original.length + manifest.length + launcher.length)
  const kib = Math.ceil(size / 1024)
  const render = (s: string) => s.replaceAll('@LAUNCHER@', hash).replaceAll('@WORK@', work)
    .replaceAll('@KIB@', String(kib)).replaceAll('@SPACE@', String(plan.reserve + kib))
  let co2Type: number | undefined
  if (state === 'fresh' || state === 'reuse') {
    if (plan.co2_types) {
      requireCheck(plan.co2)
      const sensor = await adb.checked(plan.co2)
      co2Type = sensor === 'co2_type=1' ? 1 : sensor === 'co2_type=2' ? 2 : undefined
      requireCheck(co2Type && plan.co2_types.includes(co2Type))
    }
    await adb.checked(render(profile[state]))
    if (state === 'fresh') await adb.checked(render(plan.ram))
  } else {
    await adb.checked(render(profile.verify))
  }
  return { state, onDevice: plan.on_device === true, profile, original, manifest, launcher, render, size, hash, work, co2Type }
}
export type Inspection = Awaited<ReturnType<typeof inspect>>

export async function install(adb: Session, plan: Plan, current: Inspection, load: Load, progress: Progress) {
  const { profile, render, state, original, manifest, launcher, size } = current
  requireCheck(state === 'fresh' || state === 'reuse')
  if (state === 'fresh') {
    progress('download')
    const files = new Map<string, Uint8Array>([['original', original]])
    for (const asset of plan.assets) {
      const bytes = await load(asset.name)
      requireCheck(bytes.length === asset.size && await sha(bytes) === asset.hash, 'SIGNATURE')
      files.set(asset.name, bytes)
    }
    files.set('manifest', manifest)
    files.set('launcher', launcher)
    await adb.checked(render(profile.fresh))
    await adb.checked(render(plan.ram))
    const tmp = await adb.checked(plan.allocate)
    requireCheck(/^\/tmp\/air-usb\.[a-zA-Z0-9]{6}$/.test(tmp))
    const staged = (s: string) => render(s).replaceAll('@TMP@', tmp)
    progress('upload', 0)
    await adb.upload(tmp, files, count => progress('upload', Math.floor(100 * count / size)))
    progress('publish')
    await adb.checked(staged(profile.temporary))
    await adb.checked(staged(profile.publish))
    await adb.checked(staged(plan.cleanup))
  }
  progress('arm')
  await adb.checked(render(profile.arm))
  return restart(adb, current, progress)
}

// The write is complete before the restart request. A lost acknowledgement
// must never cause the browser to repeat the write or issue a second restart.
export async function restart(adb: Session, current: Inspection, progress: Progress) {
  const script = current.state === 'trial' ? current.profile.restartKept : current.profile.restart
  if (!script) return 'manual'
  progress('restart')
  try {
    await adb.checked(current.render(script))
    return 'requested'
  } catch {
    return 'unknown'
  }
}

export async function restoreTrial(adb: Session, current: Inspection, progress: Progress) {
  requireCheck(!current.onDevice && current.state === 'trial' && current.work && current.profile.restore)
  progress('restore')
  await adb.checked(current.render(current.profile.restore))
}

function sample(text: string) {
  const m = /^([1-9]\d* [1-9]\d* [1-9]\d*)\ncycle=([1-9]\d*) displayed=([1-9]\d*)$/.exec(text)
  requireCheck(m && Number.isSafeInteger(+m[2]) && Number.isSafeInteger(+m[3]), 'HEALTH')
  return { pids: m[1], cycle: +m[2], displayed: +m[3] }
}

export async function keep(adb: Session, plan: Plan, current: Inspection, progress: Progress) {
  const { render, profile, state } = current
  requireCheck(!plan.on_device && !current.onDevice && state === 'trial')
  requireCheck(plan.sample && plan.reports?.length === 4 && plan.history && profile.activate)
  progress('verify')
  const first = sample(await adb.checked(render(plan.sample)))
  await new Promise(resolve => setTimeout(resolve, 7000))
  const last = sample(await adb.checked(render(plan.sample)))
  requireCheck(first.pids === last.pids && last.cycle > first.cycle &&
    last.displayed > first.displayed && last.displayed >= 20, 'HEALTH')
  const [health, live, day, month] = plan.reports
  const report = async (command: string) => JSON.parse(await adb.checked(command))
  const status = await report(health)
  const reading = await report(live)
  requireCheck(status.simulated === false && reading.simulated === false && reading.source === 'direct' &&
    reading.clock_available !== false && Number.isSafeInteger(status.polls) && status.polls >= last.cycle &&
    status.polls <= last.cycle + 4 && reading.sensors && !Array.isArray(reading.sensors) &&
    typeof reading.sensors === 'object' && Object.keys(reading.sensors).length, 'HEALTH')
  if (plan.co2_types) {
    const co2 = reading.sensors.co2
    requireCheck(co2?.status === 'collecting' && Number.isFinite(co2.value), 'HEALTH')
  }
  for (const [command, window, count] of [[day, '24h', 96], [month, '30d', 30]] as const) {
    const data = await report(command)
    requireCheck(data.simulated === false && data.window === window && Object.keys(reading.sensors)
      .every(k => Array.isArray(data.sensors?.[k]) && data.sensors[k].length === count), 'HEALTH')
  }
  requireCheck((await report(plan.history)).integrity === 'ok', 'HEALTH')
  progress('activate')
  await adb.checked(render(profile.activate))
  return enableOta(adb, plan, current, progress)
}

function pinnedKey() {
  return Array.from(binary(key).slice(12), b => b.toString(16).padStart(2, '0')).join('')
}

// Trust the release key for signed online updates, the same step as
// `ota-enable` over USB. Local Air is already kept, so a failure here only
// leaves OTA off. The caller requests a clean restart only on success.
async function enableOta(adb: Session, plan: Plan, current: Inspection, progress: Progress) {
  const { render, profile } = current
  const ota = profile.ota
  // Only the key that signed this plan, as pinned in the site code.
  const pinned = pinnedKey()
  if (!ota || !plan.ota_cleanup || plan.key !== pinned) return false
  try {
    progress('ota')
    const tmp = await adb.checked(plan.allocate)
    requireCheck(/^\/tmp\/air-usb\.[a-zA-Z0-9]{6}$/.test(tmp))
    const staged = (s: string) => render(s).replaceAll('@TMP@', tmp)
    const files = new Map([
      ['dispatcher', encode(ota.dispatcher)],
      ['watch', encode(ota.watch)],
      ['public.key', Uint8Array.from(pinned.match(/../g)!, h => parseInt(h, 16))],
    ])
    await adb.upload(tmp, files, () => {})
    try {
      await adb.checked(staged(ota.bootstrap))
      await adb.checked(render(ota.commit))
    } finally {
      await adb.checked(staged(plan.ota_cleanup)).catch(() => {})
    }
    return true
  } catch {
    return false
  }
}
