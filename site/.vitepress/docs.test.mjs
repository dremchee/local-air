import assert from 'node:assert/strict'
import { readdirSync, readFileSync } from 'node:fs'
import test from 'node:test'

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
