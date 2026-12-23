import { readFile } from 'node:fs/promises'
import { readPlan } from './theme/usb-install.ts'
import { updateHeader } from './theme/usb-update.ts'

export async function loadReleaseVersion() {
  const usb = new URL('../content/public/usb/', import.meta.url)
  const load = async (name: string) => new Uint8Array(await readFile(new URL(name, usb)))
  try {
    const { version, assets } = await readPlan(load)
    await updateHeader(await load('header'), version, assets)
    return version
  } catch {
    // Documentation-only previews can omit the signed packages.
    return ''
  }
}
