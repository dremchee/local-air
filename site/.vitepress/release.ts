import { readFile } from 'node:fs/promises'
import { readPlan } from './theme/usb-install.ts'
import { updateHeader } from './theme/usb-update.ts'
import type { Release } from './repository.ts'

// Only the build contacts UNGH. A stale cache must never advertise another
// version or change what the wizard will install.
export async function releaseInfo(version: string, fallback: string, request = fetch): Promise<Release> {
  const local = { version, notes: fallback.trim() }
  try {
    const response = await request('https://ungh.cc/repos/dremchee/local-air/releases/latest', {
      signal: AbortSignal.timeout(3500),
    })
    if (!response.ok) return local
    const { release } = await response.json()
    if (release?.tag !== 'v' + version || release.draft !== false || release.prerelease !== false) return local
    const notes = typeof release.markdown === 'string' ? release.markdown.trim() : ''
    const date = new Date(release.publishedAt)
    return {
      version,
      notes: notes && notes.length <= 2048 ? notes : local.notes,
      published: typeof release.publishedAt === 'string' && Number.isFinite(date.getTime())
        ? date.toISOString().slice(0, 10) : undefined,
    }
  } catch {
    return local
  }
}

export async function loadRelease() {
  const usb = new URL('../content/public/usb/', import.meta.url)
  const load = async (name: string) => new Uint8Array(await readFile(new URL(name, usb)))
  try {
    const { version, assets } = await readPlan(load)
    const header = await updateHeader(await load('header'), version, assets)
    const { notes } = JSON.parse(new TextDecoder().decode(header.slice(12, -64)))
    return releaseInfo(version, notes || '')
  } catch {
    // Documentation-only previews can omit the signed packages.
    return null
  }
}
