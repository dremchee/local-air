// Rebuild usb-versions.json, the installed versions that the browser can update
// over USB, from the signed headers of all published releases:
//
//   node --experimental-strip-types .vitepress/theme/usb-versions.mjs
//
// The site workflow runs this before each build. GITHUB_TOKEN is optional.
import { writeFileSync } from 'node:fs'
import { releaseManifests } from './usb-update.ts'

const api = 'https://api.github.com/repos/dremchee/local-air/releases'
const token = process.env.GITHUB_TOKEN
const number = tag => {
  const m = /^v(\d+)\.(\d+)\.(\d+)$/.exec(tag)
  return m ? +m[1] * 1e6 + +m[2] * 1e3 + +m[3] : 0
}

async function get(url, headers = {}) {
  for (let attempt = 1; ; attempt++) {
    try {
      const reply = await fetch(url, { headers, signal: AbortSignal.timeout(30_000) })
      if (reply.ok) return reply
      throw new Error(`${reply.status} ${url}`)
    } catch (e) {
      if (attempt === 3) throw e
      await new Promise(resolve => setTimeout(resolve, attempt * 2000))
    }
  }
}

const releases = []
for (let page = 1; ; page++) {
  const list = await (await get(`${api}?per_page=100&page=${page}`,
    token ? { Authorization: `Bearer ${token}` } : {})).json()
  releases.push(...list)
  if (list.length < 100) break
}
// Earlier releases have other startup scripts and need the desktop installer.
const usable = releases.filter(r => !r.draft && !r.prerelease && number(r.tag_name) >= 2006)
  .sort((a, b) => number(a.tag_name) - number(b.tag_name))
if (!usable.length) throw new Error('no releases found')

const versions = {}
for (const { tag_name: tag, assets } of usable) {
  const file = assets.find(a => a.name === 'local-air-cgs1.lair')
  if (!file) throw new Error(`${tag} has no update package`)
  const reply = await get(file.browser_download_url, { Range: 'bytes=0-4171' })
  if (reply.status !== 206) throw new Error(`${tag}: the server sent the whole package`)
  for (const [manifest, version] of await releaseManifests(new Uint8Array(await reply.arrayBuffer()))) {
    if ('v' + version !== tag) throw new Error(`${tag} contains version ${version}`)
    versions[manifest] = version
  }
}
writeFileSync(new URL('usb-versions.json', import.meta.url), JSON.stringify(versions, null, 2) + '\n')
console.log(`${usable.length} releases, ${usable[0].tag_name} to ${usable.at(-1).tag_name}`)
