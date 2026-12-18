import assert from 'node:assert/strict'
import { readdirSync, readFileSync } from 'node:fs'
import test from 'node:test'
import { tour } from './tour.ts'

const root = new URL('../', import.meta.url)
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

test('Tour links and bookmarks resolve to the same chapters in both languages', () => {
  const chapters = tour.map(topic => topic.slug + '.md').sort()
  const anchors = tour.flatMap(topic => topic.sections)
  assert.equal(new Set(anchors).size, anchors.length, 'Ambiguous tour bookmark')
  for (const dir of [root, ru]) {
    const folder = new URL('interface/', dir)
    assert.deepEqual(pages(folder), chapters)
    for (const topic of tour) {
      const file = topic.slug + '.md'
      const source = readFileSync(new URL(file, folder), 'utf8')
      const titleId = source.match(/^# .+ \{#([\w-]+)\}$/m)?.[1]
      assert.deepEqual([titleId, ...sections(folder, file)], topic.sections, file)
      assert.ok(readFileSync(new URL('public/screens/cgs1-' + topic.image + '.png', root)).length)
    }
  }
})
