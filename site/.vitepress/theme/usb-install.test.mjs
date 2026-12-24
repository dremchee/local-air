import assert from 'node:assert/strict'
import { existsSync, readFileSync } from 'node:fs'
import { spawnSync } from 'node:child_process'
import test from 'node:test'
import { inspect, install, keep, restart, restoreTrial, sha, verifyPlan } from './usb-install.ts'
import { choose, withDevice } from './usb-device.ts'
import { key } from './usb-pin.ts'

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
    // Releases before 0.2.2 have no OTA step. A push to main may build the site
    // before the release of the same commit is published.
    const { ota, ...scripts } = variant
    const entries = [...Object.entries(scripts), ...Object.entries(ota ?? {}).map(([k, v]) => ['ota.' + k, v])]
    for (const [name, template] of entries) {
      if (template === null || ['manifest', 'original'].includes(name)) continue
      const input = template.replaceAll('@WORK@', '/tmp/air-station.123456')
        .replaceAll('@TMP@', '/tmp/air-usb.123456').replaceAll('@LAUNCHER@', 'a'.repeat(64))
        .replaceAll('@STOCK@', 'true').replaceAll('@SPACE@', '25000')
      assert.doesNotMatch(input, /@[A-Z]+@/)
      if (!['launcher', 'ota.dispatcher', 'ota.watch'].includes(name)) assert.ok(Buffer.byteLength(input) < 4000, name)
      assert.equal(spawnSync('sh', ['-n'], {input}).status, 0, name)
    }
  }
  bytes[10] ^= 1
  await assert.rejects(verifyPlan(bytes, signature), /SIGNATURE/)
})

test('only the picker can report cancellation when USB disappears', async () => {
  const missing = () => { throw new DOMException('Unavailable', 'NotFoundError') }
  await assert.rejects(choose({ requestDevice: async () => missing() }), { message: 'cancelled' })
  const log = []
  const device = {
    configuration: { interfaces: [{ interfaceNumber: 0, alternate: {
      interfaceClass: 255, interfaceSubclass: 66, interfaceProtocol: 1,
      endpoints: ['in', 'out'].map((direction, i) => ({ direction, type: 'bulk', endpointNumber: i + 1 })),
    } }] },
    async open() {}, async claimInterface() {},
    async releaseInterface() { log.push('release') },
    async close() { log.push('close') },
  }
  await assert.rejects(withDevice(device, missing), { message: 'USB_LOST' })
  assert.deepEqual(log, ['release', 'close'])
  await assert.rejects(withDevice({ ...device, open: missing }, assert.fail), { message: 'USB_LOST' })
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
      assert.deepEqual(files.get('original'), original)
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

test('the signed CO2 query identifies both revisions and rejects ambiguous profiles before staging', async () => {
  for (const [raw, type] of [['co2_type=1', 1], ['co2_type=2', 2], ['co2_type=3'], ['co2_type=1\nco2_type=2']]) {
    const { adb, plan, log, responses } = await fixture()
    plan.co2_types = [1, 2]
    plan.co2 = 'sensor'
    responses.sensor = raw
    if (type) assert.equal((await inspect(adb, plan)).co2Type, type)
    else await assert.rejects(inspect(adb, plan), /CHECK/)
    assert.equal(log.includes('check 101'), !!type)
    assert.ok(!log.includes('allocate'))
  }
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
  for (const mode of ['history', 'stale', 'missing', 'ready', 'legacy']) {
    const { adb, plan, log, reports } = await fixture('/tmp/air-station.abc123')
    const valid = mode === 'ready' || mode === 'legacy'
    if (mode !== 'legacy') {
      plan.co2_types = [1, 2]
      reports.stateJson.sensors.co2 = {
        status: mode === 'stale' ? 'stale' : 'collecting', value: mode === 'missing' ? null : 628,
      }
    }
    if (mode === 'history') reports.history.integrity = 'failed'
    const result = keep(adb, plan, await inspect(adb, plan), () => {})
    await Promise.resolve()
    t.mock.timers.tick(7000)
    if (valid) await result
    else await assert.rejects(result, /HEALTH/)
    assert.equal(log.includes('activate /tmp/air-station.abc123'), valid)
  }
})

test('keep trusts only the pinned release key for OTA and survives an OTA failure', async t => {
  t.mock.timers.enable({apis: ['setTimeout']})
  const pinned = Buffer.from(key, 'base64').subarray(12).toString('hex')
  for (const [planKey, commitFails, expected] of [[pinned, false, true], [pinned, true, false], ['00'.repeat(32), false, false]]) {
    const { adb, plan, log, responses } = await fixture('/tmp/air-station.abc123')
    plan.key = planKey
    plan.ota_cleanup = 'ota-clean @TMP@'
    plan.variants.app.ota = { dispatcher: 'd', watch: 'w', bootstrap: 'boot @TMP@', commit: 'commit @WORK@' }
    let uploaded
    adb.upload = async (dir, files) => { uploaded = files; log.push('upload') }
    const checked = adb.checked
    adb.checked = async cmd => {
      if (commitFails && cmd.startsWith('commit')) throw new Error('CHECK')
      return checked(cmd)
    }
    const result = keep(adb, plan, await inspect(adb, plan), () => {})
    // Let the first sample finish so the 7-second wait is registered.
    for (let i = 0; i < 10; i++) await Promise.resolve()
    t.mock.timers.tick(7000)
    assert.equal(await result, expected)
    assert.ok(log.includes('activate /tmp/air-station.abc123'))
    if (planKey !== pinned) {
      assert.ok(!log.includes('upload'))
      continue
    }
    assert.equal(responses.allocate, '/tmp/air-usb.abcdef')
    assert.equal(Buffer.from(uploaded.get('public.key')).toString('hex'), pinned)
    assert.deepEqual(log.slice(log.indexOf('activate /tmp/air-station.abc123') + 1),
      ['allocate', 'upload', 'boot /tmp/air-usb.abcdef', ...(commitFails ? [] : ['commit /tmp/air-station.abc123']),
        'ota-clean /tmp/air-usb.abcdef'])
  }
})

test('signed restart is last and a lost acknowledgement never repeats a write', async () => {
  for (const fail of ['arm', 'restart', 'none']) {
    const { adb, plan, file, log } = await fixture('reuse')
    plan.variants.app.restart = 'restart'
    const info = await inspect(adb, plan)
    const checked = adb.checked
    adb.checked = async command => {
      const result = await checked(command)
      if (command === fail) throw Error('USB_LOST')
      return result
    }
    const result = install(adb, plan, info, () => file, () => {})
    if (fail === 'arm') await assert.rejects(result)
    else assert.equal(await result, fail === 'restart' ? 'unknown' : 'requested')
    assert.deepEqual(log.slice(log.indexOf('arm')), fail === 'arm' ? ['arm'] : ['arm','restart'])
  }
})

test('restoring an active trial never arms or keeps the installation', async () => {
  for (const state of ['fresh','armed','kept','/tmp/air-station.abc123']) {
    const {adb, plan, log} = await fixture(state)
    const info = await inspect(adb, plan)
    await assert.rejects(restoreTrial(adb, info, assert.fail))
    info.profile.restore = 'restore @WORK@'
    if (info.state !== 'trial') await assert.rejects(restoreTrial(adb, info, assert.fail))
    else {
      await restoreTrial(adb, info, () => {})
      assert.equal(log.at(-1), 'restore ' + state)
      info.profile.restartKept = 'restart @WORK@'
      assert.equal(await restart(adb,info,()=>{}),'requested')
      assert.equal(log.at(-1), 'restart ' + state)
    }
    assert.ok(!log.some(cmd => /activate|arm$/.test(cmd)))
  }
})

test('LCD confirmation ends browser writes at restart, including after a lost reply', async () => {
  for (const lost of [false, true]) {
    const { plan, adb, log, file, responses } = await fixture()
    plan.on_device = true
    plan.variants.app.restart = 'restart'
    const checked = adb.checked
    adb.checked = async command => {
      const result = await checked(command)
      if (lost && command === 'restart') throw new Error('USB_LOST')
      return result
    }
    const current = await inspect(adb, plan)
    assert.equal(current.onDevice, true)
    assert.equal(await install(adb, plan, current, () => file, () => {}), lost ? 'unknown' : 'requested')
    assert.deepEqual(log.slice(-2), ['arm', 'restart'])
    responses.state = '/tmp/air-station.123456'
    plan.variants.app.restore = 'restore'
    const trial = await inspect(adb, plan)
    const before = log.length
    await assert.rejects(keep(adb, plan, trial, assert.fail), /CHECK/)
    await assert.rejects(restoreTrial(adb, trial, assert.fail), /CHECK/)
    assert.equal(log.length, before)
  }
})

test('kept installations offer an update only for a recognized older active manifest', async () => {
  const { adb, plan, log, responses } = await fixture('kept')
  plan.on_device = true
  plan.version = '0.2.8'
  plan.key = 'a'.repeat(64)
  // The launcher names the original startup file. The pins of the scripts on
  // the device follow from it, not from the scripts in the new launcher.
  plan.variants.app.launcher += 'c5fb99932f7095604278fd0634f3597f3678cff841ae8433438164a3ffd69a70\n'
  const active = '8f7db863094dcbb621e7caa9f91d82fd1ff89a69c69c8409ca466d1fd49ade78'
  const scripts = { probe: 'probe', check: 'check @OLD@ @DISPATCHER@ @WATCH@', publish: 'publish' }
  responses.probe = active
  const info = await inspect(adb, plan, async () => scripts)
  assert.equal(info.state, 'update')
  assert.equal(info.update.version, '0.2.6')
  assert.ok(log.includes('check ' + active +
    ' 7a6727db9cb5b8d1be545ba34d73b0e3f2a92669decab6cd9f20c08c69059e6e' +
    ' 31d7f682e5d1524b17711db81875e2636aa7f79bf6f35f894d88ae25c08581f4'))
  assert.ok(!log.includes('allocate'))
  // A monitor installed from 0.2.14 has other scripts. No version tells which
  // ones, so the read-only check is tried with each released pair.
  const checked = adb.checked
  const newer = 'd67db8d678bc9fdda573cadf61c00cc54a0ef7273c888a029a3cc2dff27e4709'
  let reply = 'CHECK'
  adb.checked = async cmd => {
    if (cmd.startsWith('check ') && !cmd.includes(newer)) throw new Error(reply)
    return checked(cmd)
  }
  // Installed over USB, the original startup file and the guard of 0.2.16.
  responses.probe = '8911896b1bcc4c0475b4b408bcf0b4afb62c54f42021503db7ab7993f6014ec2'
  plan.version = '0.2.17'
  const later = await inspect(adb, plan, async () => scripts)
  assert.equal(later.update.version, '0.2.16')
  assert.ok(later.update.check.includes(newer) && later.update.publish.includes(newer))
  // Only a refused check leads to the next pair.
  reply = 'USB_LOST'
  await assert.rejects(inspect(adb, plan, async () => scripts), /USB_LOST/)
  adb.checked = async cmd => {
    if (cmd.startsWith('check ')) throw new Error('CHECK')
    return checked(cmd)
  }
  await assert.rejects(inspect(adb, plan, async () => scripts), /USB_NOT_READY/)
  adb.checked = checked
  responses.probe = active
  plan.version = '0.2.5'
  await assert.rejects(inspect(adb, plan, async () => scripts), /USB_VERSION/)
  plan.version = '0.2.8'
  responses.probe = 'd'.repeat(64)
  await assert.rejects(inspect(adb, plan, async () => scripts), /USB_VERSION/)
  responses.probe = await sha(Buffer.from(plan.variants.app.manifest))
  assert.equal((await inspect(adb, plan, async () => scripts)).state, 'kept')
  assert.ok(!log.includes('allocate'))
})
