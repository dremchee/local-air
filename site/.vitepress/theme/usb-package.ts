import { withBase } from 'vitepress'
import { requireCheck } from './usb-install'

export async function load(file: string) {
  try {
    const response = await fetch(withBase('/usb/' + file), {
      mode: 'same-origin', credentials: 'omit', redirect: 'error', signal: AbortSignal.timeout(60000),
    })
    requireCheck(response.ok)
    return new Uint8Array(await response.arrayBuffer())
  } catch {
    throw new Error('PACKAGE')
  }
}
