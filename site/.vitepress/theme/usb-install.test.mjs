import assert from 'node:assert/strict'
import { existsSync, readFileSync } from 'node:fs'
import { spawnSync } from 'node:child_process'
import test from 'node:test'
import { inspect, install, keep, sha, verifyPlan } from './usb-install.ts'

const dir = new URL('../../content/public/usb/', import.meta.url)
const load = name => new Uint8Array(readFileSync(new URL(name, dir)))
const staged = existsSync(new URL('plan.json', dir))
test('Pages includes the release plan, ARM pair and guard', { skip: !staged && !process.env.CI }, async () => {
  const bytes = load('plan.json')
  const signature = load('plan.sig')
  const plan = await verifyPlan(bytes, signature)
  assert.match(plan.version, /^\d+\.\d+\.\d+$/)
  for (const asset of plan.assets) {
    const file = load(asset.name)
    assert.equal(file.byteLength, asset.size)
    assert.equal(await sha(file), asset.hash)
  }
  for (const variant of Object.values(plan.variants)) {
    assert.ok(variant.launcher.includes('@STOCK@'))
    for (const [name, template] of Object.entries(variant)) {
      if (['manifest', 'original'].includes(name)) continue
      const input = template.replaceAll('@WORK@', '/tmp/air-station.123456')
        .replaceAll('@TMP@', '/tmp/air-usb.123456').replaceAll('@LAUNCHER@', 'a'.repeat(64))
        .replaceAll('@STOCK@', 'true').replaceAll('@SPACE@', '25000')
      assert.doesNotMatch(input, /@[A-Z]+@/)
      if (name !== 'launcher') assert.ok(Buffer.byteLength(input) < 4000, name)
      assert.equal(spawnSync('sh', ['-n'], {input}).status, 0, name)
    }
  }
  bytes[10] ^= 1
  await assert.rejects(verifyPlan(bytes, signature), /SIGNATURE/)
})

async function fixture(state = 'fresh') {
  const original = Buffer.from('#!/bin/sh\necho "$&"\n')
  const file = Buffer.from('ARM test image')
  const variant = {
    original: await sha(original), launcher: 'stock() {\n@STOCK@\n}', manifest: 'test',
    fresh: 'check @SPACE@', reuse: 'same', temporary: 'temp @TMP@', verify: 'verify',
    publish: 'publish @TMP@', arm: 'arm', activate: 'activate @WORK@',
  }
  const plan = {
    hardware: 'hardware', state: 'state', variants: { app: variant }, reserve: 100,
    assets: [{name: 'air-display', size: file.length, hash: await sha(file)}],
    ram: 'ram @KIB@', allocate: 'allocate', cleanup: 'cleanup @TMP@',
    sample: 'sample', reports: ['health','stateJson','day','month'], history: 'history',
  }
  const log = []
  const reports = {
    health: { simulated: false, polls: 33 }, stateJson: { simulated: false, source: 'direct', sensors: { co2: {} } },
    day: { simulated: false, window: '24h', sensors: { co2: Array(96) } },
    month: { simulated: false, window: '30d', sensors: { co2: Array(30) } }, history: { integrity: 'ok' },
  }
  let cycle = 31
  const responses = { hardware: 'app', state, allocate: '/tmp/air-usb.abcdef' }
  const adb = {
    async checked(cmd) {
      log.push(cmd)
      if (cmd === 'sample') return '1 2 3\ncycle=' + (++cycle) + ' displayed=' + cycle
      return responses[cmd] ?? JSON.stringify(reports[cmd])
    },
    async startup() { return original },
    async upload(dir, files) {
      assert.equal(dir, responses.allocate)
      assert.equal(Buffer.from(files.get('launcher')).toString(), 'stock() {\necho "$&"\n\n}')
      log.push('upload')
    },
  }
  return { adb, plan, log, file, reports, responses }
}

test('read-only check precedes staging, copy verification and trial, never automatic keep', async () => {
  const { adb, plan, log, file } = await fixture()
  const info = await inspect(adb, plan)
  assert.deepEqual(log, ['hardware','state','check 101','ram 1'])
  await install(adb, plan, info, () => file, () => {})
  assert.deepEqual(log.slice(4), ['check 101','ram 1','allocate','upload','temp /tmp/air-usb.abcdef',
    'publish /tmp/air-usb.abcdef','cleanup /tmp/air-usb.abcdef','arm'])
})

test('unknown profile, launcher, tampered binary, bad path or lost USB cannot arm startup', async () => {
  for (const failure of ['model', 'stock', 'file', 'path', 'disconnect']) {
    const { adb, plan, log, file, responses } = await fixture()
    if (failure === 'model') responses.hardware = 'other'
    if (failure === 'stock') adb.startup = async () => Buffer.from('unknown')
    if (failure === 'file') file[0] ^= 1
    if (failure === 'path') responses.allocate += ';echo'
    if (failure === 'disconnect') adb.upload = async () => { throw new Error('lost') }
    await assert.rejects(async () => install(adb, plan, await inspect(adb, plan), () => file, () => {}))
    assert.ok(!log.some(cmd => /publish|arm/.test(cmd)))
    if (['file', 'model', 'stock'].includes(failure)) assert.ok(!log.includes('allocate'))
  }
})

test('resume a matching copy without another upload and refuse to install over an active trial', async () => {
  for (const state of ['reuse','armed','kept','/tmp/air-station.123456']) {
    const { adb, plan, log } = await fixture(state)
    const info = await inspect(adb, plan)
    const result = install(adb, plan, info, assert.fail, () => {})
    if (state === 'reuse') await result
    else await assert.rejects(result)
    assert.equal(log.includes('arm'), state === 'reuse')
    assert.ok(!log.includes('upload'))
  }
})

test('trial verifies live progress and history before activation', async t => {
  t.mock.timers.enable({apis: ['setTimeout']})
  for (const valid of [false, true]) {
    const { adb, plan, log, reports } = await fixture('/tmp/air-station.abc123')
    if (!valid) reports.history.integrity = 'failed'
    const result = keep(adb, plan, await inspect(adb, plan), () => {})
    await Promise.resolve()
    t.mock.timers.tick(7000)
    if (valid) await result
    else await assert.rejects(result, /HEALTH/)
    assert.equal(log.includes('activate /tmp/air-station.abc123'), valid)
  }
})
