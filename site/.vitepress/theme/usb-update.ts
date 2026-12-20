import { requireCheck, sha, verify } from './usb-verify.ts'

// The browser never takes version strings or paths from the USB serial number.
// SHA-256 of each signed plan's manifest, for both supported SnowApp variants.
const versions = new Map([
  ['3fd6310630a5e2b4e1cbefd006045a9dfd3132c8ff90d5501dd7d9fa8b3e39ca', '0.2.6'],
  ['8f7db863094dcbb621e7caa9f91d82fd1ff89a69c69c8409ca466d1fd49ade78', '0.2.6'],
  ['9d516c05e9e689c0ab94e9df3259cfebe2739849d815d0ab8a3e52aff64a18be', '0.2.7'],
  ['3d58624e42245a398b1e53e8a0110f63c4da367e9d2573b83078d9702d36decf', '0.2.7'],
  ['d67e7bdaf5fc0092454099e8781183324f869c30a846566f96088146c9f4181a', '0.2.8'],
  ['036e4573dc8b4f0bd3fb33b44ce203eb71e3fa05cebc5439eea3962d3a9dad93', '0.2.8'],
])
const encode = (s: string) => new TextEncoder().encode(s)
const decode = (b: Uint8Array) => new TextDecoder('utf-8', { fatal: true }).decode(b)
export async function verifyUpdateScripts(bytes: Uint8Array, signature: Uint8Array) {
  await verify(bytes, signature)
  const [probe, check, publish, cleanup] = decode(bytes).split(/\n# --- (?:check|publish|cleanup)\n/)
  requireCheck(probe && check && publish && cleanup, 'SIGNATURE')
  return { probe, check, publish, cleanup }
}
type Scripts = Awaited<ReturnType<typeof verifyUpdateScripts>>

function sequence(version: string) {
  requireCheck(/^\d{1,3}\.\d{1,3}\.\d{1,3}$/.test(version), 'USB_VERSION')
  return version.split('.').reduce((n, part) => n * 1000 + Number(part), 0)
}

// Match the running dispatcher and supervisor to those in the signed USB
// launcher. A different boot contract needs separate migration support.
export async function prepareUpdate(scripts: Scripts, old: string, target: string,
  next: string, launcher: string, publicKey: string | null) {
  const version = versions.get(old)
  requireCheck(version && sequence(version) < sequence(target), 'USB_VERSION')
  requireCheck(publicKey && /^[0-9a-f]{64}$/.test(publicKey), 'SIGNATURE')
  const pin = async (label: string) => {
    const marker = "<<'" + label + "'\n"
    const start = launcher.indexOf(marker)
    const end = launcher.indexOf('\n' + label + '\n', start + marker.length)
    requireCheck(start >= 0 && end > start, 'USB_VERSION')
    return sha(encode(launcher.slice(start + marker.length, end + 1)))
  }
  const check = scripts.check.replace('@OLD@', old).replace('@NEW@', next)
    .replace('@SEQUENCE@', String(sequence(target)))
    .replace('@KEY@', await sha(Uint8Array.from(publicKey.match(/../g)!, pair => parseInt(pair, 16))))
    .replace('@WATCH@', await pin('END_WATCH')).replace('@DISPATCHER@', await pin('END_DISPATCHER'))
  return { old, version, check, publish: check + '\n' + scripts.publish, cleanup: scripts.cleanup }
}

// Keep the same signed receipt as a Wi-Fi update. The two download channels
// must refer to the very same ARM pair, even while Pages is being refreshed.
export async function updateHeader(bytes: Uint8Array, version: string,
  assets: { name: string, hash: string, size: number }[]) {
  requireCheck(bytes.length >= 76 && decode(bytes.slice(0, 8)) === 'LAIRPKG1', 'SIGNATURE')
  const end = 12 + new DataView(bytes.buffer, bytes.byteOffset).getUint32(8)
  requireCheck(end <= 4108 && bytes.length >= end + 64, 'SIGNATURE')
  await verify(bytes.slice(0, end), bytes.slice(end, end + 64), false)
  const release = JSON.parse(decode(bytes.slice(12, end)))
  requireCheck(release.target === 'CGS1-r1-4.1.8_0287-pair-v1' && release.version === version &&
    release.sequence === sequence(version), 'SIGNATURE')
  for (const [file, image] of [['air-service', release.station], ['air-display', release.panel]] as const) {
    const asset = assets.find(asset => asset.name === file)
    requireCheck(asset && asset.hash === image.sha256 && asset.size === image.bytes, 'SIGNATURE')
  }
  return bytes.slice(0, end + 64)
}
