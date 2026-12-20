import { key } from './usb-pin.ts'

const encode = (s: string) => new TextEncoder().encode(s)
export async function sha(bytes: Uint8Array) {
  const hash = await crypto.subtle.digest('SHA-256', new Uint8Array(bytes))
  return Array.from(new Uint8Array(hash), n => n.toString(16).padStart(2, '0')).join('')
}
export function requireCheck(ok: unknown, code = 'CHECK'): asserts ok {
  if (!ok) throw new Error(code)
}

export async function verify(bytes: Uint8Array, signature: Uint8Array, usb = true) {
  const pub = await crypto.subtle.importKey('spki', Uint8Array.from(atob(key), c => c.charCodeAt(0)), 'Ed25519', false, ['verify'])
  const data = usb ? new Uint8Array(8 + bytes.length) : new Uint8Array(bytes)
  if (usb) {
    data.set(encode('LAIRUSB1'))
    data.set(bytes, 8)
  }
  requireCheck(await crypto.subtle.verify('Ed25519', pub, new Uint8Array(signature), data), 'SIGNATURE')
}
