import assert from 'node:assert/strict'
import { readdirSync, readFileSync } from 'node:fs'
import test from 'node:test'
import { chapters } from './chapters.ts'

const root = new URL('../content/', import.meta.url)
const ru = new URL('ru/', root)

function pages(dir) {
  return readdirSync(dir).filter(file => file.endsWith('.md') && file !== 'README.md').sort()
}

// VitePress carries the current fragment over when changing language.
function sections(dir, file) {
  const source = readFileSync(new URL(file, dir), 'utf8')
  return Array.from(source.matchAll(/^#{2,3} .+$/gm), ([heading]) => {
    const id = heading.match(/\{#([\w-]+)\}$/)?.[1]
    assert.ok(id, `Missing stable section ID in ${file} at ${heading}`)
    return id
  })
}

test('English and Russian have matching articles and section links', () => {
  assert.deepEqual(pages(root), pages(ru))
  for (const file of pages(root)) {
    const ids = sections(root, file)
    assert.equal(new Set(ids).size, ids.length, `Duplicate section ID in ${file}`)
    assert.deepEqual(sections(ru, file), ids, file)
  }
})

for (const [section, topics] of Object.entries(chapters)) {
  test(section + ' bookmarks resolve to the same chapters in both languages', () => {
    const files = topics.map(topic => topic.slug + '.md').sort()
    const anchors = topics.flatMap(topic => topic.sections)
    assert.equal(new Set(anchors).size, anchors.length, 'Ambiguous bookmark')
    for (const dir of [root, ru]) {
      const folder = new URL(section + '/', dir)
      assert.deepEqual(pages(folder), files)
      for (const topic of topics) {
        const file = topic.slug + '.md'
        const source = readFileSync(new URL(file, folder), 'utf8')
        const titleId = source.match(/^# .+ \{#([\w-]+)\}$/m)?.[1]
        const ids = sections(folder, file)
        if (titleId) ids.unshift(titleId)
        assert.deepEqual(ids, topic.sections, file)
        if (section === 'interface') {
          const screenshots = new Set(source.match(/\/screens\/[\w-]+\.png/g))
          assert.ok(screenshots.size, `Missing screenshots in ${file}`)
          for (const path of screenshots) {
            assert.ok(readFileSync(new URL('public' + path, root)).length, path)
          }
        }
      }
    }
  })
}

const locales = new URL('./theme/locales/', import.meta.url)
const dictionaries = lang => readdirSync(new URL(lang + '/', locales)).filter(f => f.endsWith('.ts')).sort()

test('all UI dictionaries have matching keys and nonempty translations', async () => {
  const files = dictionaries('en')
  assert.deepEqual(dictionaries('ru'), files)
  function compare(a, b, path) {
    if (typeof a === 'string') {
      assert.ok(a.trim() && typeof b === 'string' && b.trim(), path)
      return
    }
    assert.equal(Array.isArray(a), Array.isArray(b), path)
    assert.deepEqual(Object.keys(a).sort(), Object.keys(b).sort(), path)
    for (const k of Object.keys(a)) compare(a[k], b[k], path + '.' + k)
  }
  for (const file of files) {
    const { default: en } = await import(new URL('en/' + file, locales))
    const { default: ru } = await import(new URL('ru/' + file, locales))
    compare(en, ru, file)
    if (file === 'usb.ts') assert.equal(en.steps.length, 5)
    if (file === 'docs.ts') {
      const topics = Object.values(chapters).flat()
      assert.deepEqual(Object.keys(en.topics).sort(), topics.map(t => t.slug).sort())
      for (const topic of chapters.interface) assert.ok(en.topics[topic.slug].summary)
    }
  }
})

test('release notes follow the USB version and never use HTML or asset URLs', async () => {
  const { releaseInfo } = await import('./release.ts')
  const release = {
    tag: 'v0.2.8', draft: false, prerelease: false, publishedAt: '2026-12-20T18:18:06Z',
    markdown: '- Changes\n', html: '<div>ignored</div>', assets: [{ url: 'https://example.org' }],
  }
  const lookup = changes => releaseInfo('0.2.8', 'Offline', async () =>
    Response.json({ release: { ...release, ...changes } }))
  assert.deepEqual(await lookup({}), { version: '0.2.8', notes: '- Changes', published: '2026-12-20' })
  for (const changes of [{ tag: 'v0.2.7' }, { tag: 'v0.2.9' }, { draft: true }, { prerelease: true }]) {
    assert.deepEqual(await lookup(changes), { version: '0.2.8', notes: 'Offline' })
  }
  assert.equal((await lookup({ publishedAt: 'invalid' })).published, undefined)
  assert.equal((await lookup({ markdown: null })).notes, 'Offline')
})

test('release notes fall back to the package when UNGH is unavailable', async () => {
  const { releaseInfo } = await import('./release.ts')
  for (const request of [async () => { throw new Error('timeout') }, async () => Response.error(), async () => new Response('bad json')]) {
    assert.deepEqual(await releaseInfo('0.2.8', 'Offline', request), { version: '0.2.8', notes: 'Offline' })
  }
})
