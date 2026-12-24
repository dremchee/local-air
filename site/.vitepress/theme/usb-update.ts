import released from '../../../station/scripts/appliance/released.json' with { type: 'json' }
import versions from './usb-versions.json' with { type: 'json' }
import { requireCheck, sha, verify } from './usb-verify.ts'

// The browser never takes version strings or paths from the USB serial number.
// SHA-256 of each installed manifest, written by usb-versions.mjs from the
// signed headers of the published releases.
const known = new Map(Object.entries<string>(versions))
const encode = (s: string) => new TextEncoder().encode(s)
const decode = (b: Uint8Array) => new TextDecoder('utf-8', { fatal: true }).decode(b)
export async function verifyUpdateScripts(bytes: Uint8Array, signature: Uint8Array) {
  await verify(bytes, signature)
  return splitUpdateScripts(bytes)
}
export function splitUpdateScripts(bytes: Uint8Array) {
  const [probe, check, publish, cleanup] = decode(bytes).split(/\n# --- (?:check|publish|cleanup)\n/)
  requireCheck(probe && check && publish && cleanup, 'SIGNATURE')
  return { probe, check, publish, cleanup }
}
type Scripts = ReturnType<typeof splitUpdateScripts>

function sequence(version: string) {
  requireCheck(/^\d{1,3}\.\d{1,3}\.\d{1,3}$/.test(version), 'USB_VERSION')
  return version.split('.').reduce((n, part) => n * 1000 + Number(part), 0)
}

// An update keeps the dispatcher and supervisor of the first installation, or
// of the last ota-refresh. The version does not tell which: Wi-Fi updates do
// not replace them. Returns one update for each released pair of scripts, the
// signed check passes only with the one on the monitor.
export async function prepareUpdates(scripts: Scripts, old: string, target: string,
  next: string, launcher: string, publicKey: string | null) {
  const version = known.get(old)
  requireCheck(version && sequence(version) < sequence(target), 'USB_VERSION')
  requireCheck(publicKey && /^[0-9a-f]{64}$/.test(publicKey), 'SIGNATURE')
  const pairs = Object.entries(released.startup).find(([original]) => launcher.includes(original))?.[1]
  requireCheck(pairs, 'USB_VERSION')
  const key = await sha(Uint8Array.from(publicKey.match(/../g)!, pair => parseInt(pair, 16)))
  return pairs.map(([dispatcher, watch]) => {
    const check = scripts.check.replace('@OLD@', old).replace('@NEW@', next)
      .replace('@SEQUENCE@', String(sequence(target))).replace('@KEY@', key)
      .replace('@WATCH@', watch).replace('@DISPATCHER@', dispatcher)
    return { old, version, check, publish: check + '\n' + scripts.publish, cleanup: scripts.cleanup }
  })
}
export type Update = Awaited<ReturnType<typeof prepareUpdates>>[number]

// Manifests a release can have on a monitor. A Wi-Fi update keeps the OEM file
// and the guard of the USB installation, so each known guard gives another one.
export async function releaseManifests(header: Uint8Array) {
  const { version, station, panel } = await readHeader(header)
  const manifests: [string, string][] = []
  for (const original of Object.keys(released.startup)) {
    for (const guard of released.guards) {
      const text = `${original}  original\n${station.sha256}  air-service\n` +
        `${panel.sha256}  air-display\n${guard}  appliance-guard.sh\n`
      manifests.push([await sha(encode(text)), version])
    }
  }
  return manifests
}

async function readHeader(bytes: Uint8Array) {
  requireCheck(bytes.length >= 76 && decode(bytes.slice(0, 8)) === 'LAIRPKG1', 'SIGNATURE')
  const end = 12 + new DataView(bytes.buffer, bytes.byteOffset).getUint32(8)
  requireCheck(end <= 4108 && bytes.length >= end + 64, 'SIGNATURE')
  await verify(bytes.slice(0, end), bytes.slice(end, end + 64), false)
  const release = JSON.parse(decode(bytes.slice(12, end)))
  requireCheck(release.target === 'CGS1-r1-4.1.8_0287-pair-v1' &&
    release.sequence === sequence(release.version), 'SIGNATURE')
  return { ...release, signed: bytes.slice(0, end + 64) }
}

// Keep the same signed receipt as a Wi-Fi update. The two download channels
// must refer to the very same ARM pair, even while Pages is being refreshed.
export async function updateHeader(bytes: Uint8Array, version: string,
  assets: { name: string, hash: string, size: number }[]) {
  const release = await readHeader(bytes)
  requireCheck(release.version === version, 'SIGNATURE')
  for (const [file, image] of [['air-service', release.station], ['air-display', release.panel]] as const) {
    const asset = assets.find(asset => asset.name === file)
    requireCheck(asset && asset.hash === image.sha256 && asset.size === image.bytes, 'SIGNATURE')
  }
  return release.signed as Uint8Array
}
