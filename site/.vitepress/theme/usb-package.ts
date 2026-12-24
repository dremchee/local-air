import { withBase } from 'vitepress'
import { requireCheck } from './usb-verify'
import { verifyUpdateScripts } from './usb-update'

export async function load(file: string) {
  try {
    const response = await fetch(withBase('/usb/' + file), {
      cache: 'no-cache', mode: 'same-origin', credentials: 'omit', redirect: 'error', signal: AbortSignal.timeout(60000),
    })
    requireCheck(response.ok)
    return new Uint8Array(await response.arrayBuffer())
  } catch {
    throw new Error('PACKAGE')
  }
}

export async function loadUpdateScripts() {
  const [script, signature] = await Promise.all(['update.sh', 'update.sig'].map(name => load(name)))
  return verifyUpdateScripts(script, signature)
}
