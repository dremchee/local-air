import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { existsSync, linkSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import test from 'node:test'
import released from '../../../station/scripts/appliance/released.json' with { type: 'json' }
import { install, inspect, readPlan, sha } from './usb-install.ts'
import { prepareUpdates, releaseManifests, splitUpdateScripts, updateHeader, verifyUpdateScripts } from './usb-update.ts'

const dir = new URL('../../content/public/', import.meta.url)
const load = name => new Uint8Array(readFileSync(new URL('usb/' + name, dir)))
// The commands of the next release. Its workflow signs them.
const source = splitUpdateScripts(readFileSync(
  new URL('../../../station/scripts/appliance/usb-update.sh', import.meta.url)))
const commands = () => verifyUpdateScripts(load('update.sh'), load('update.sig'))
const unsigned = { skip: !process.env.CI && !existsSync(new URL('usb/update.sig', dir)) }
const old = '8f7db863094dcbb621e7caa9f91d82fd1ff89a69c69c8409ca466d1fd49ade78'
const digest = value => sha(Buffer.from(value))

test('only signed update scripts can be used', unsigned, async () => {
  await commands()
  const changed = Buffer.concat([load('update.sh'), Buffer.from(' ')])
  await assert.rejects(verifyUpdateScripts(changed, load('update.sig')), /SIGNATURE/)
})

test('the next update commands fit legacy ADB', async () => {
  const updates = await prepareUpdates(source, old, '999.999.999', 'e'.repeat(64),
    Object.keys(released.startup)[0], 'a'.repeat(64))
  for (const command of [source.probe, ...updates.flatMap(u => [u.check, u.publish, u.cleanup])]) {
    const input = command.replaceAll('@TMP@', '/tmp/air-usb.123456').replaceAll('@SPACE@', '25000')
      .replaceAll('@LAUNCHER@', 'f'.repeat(64)).replaceAll('@HEADER@', 'a'.repeat(64))
    assert.doesNotMatch(input, /@[A-Z]+@/)
    assert.ok(Buffer.byteLength(input) < 4000, String(Buffer.byteLength(input)))
    assert.equal(spawnSync('sh', ['-n'], { input }).status, 0)
  }
})

test('published USB pair matches the signed OTA header and fits legacy ADB', {
  skip: !process.env.CI && !existsSync(new URL('usb/update.sig', dir)),
}, async () => {
  const plan = await readPlan(load)
  const bytes = load('header')
  const header = await updateHeader(bytes, plan.version, plan.assets)
  assert.ok(header.length <= 4172)
  await assert.rejects(updateHeader(bytes, '9.9.9', plan.assets), /SIGNATURE/)
  // The deployed site recognizes this release when the next one is out.
  const manifests = new Map(await releaseManifests(bytes))
  for (const profile of Object.values(plan.variants)) {
    assert.equal(manifests.get(await digest(profile.manifest)), plan.version)
  }
  bytes[12] ^= 1
  await assert.rejects(releaseManifests(bytes), /SIGNATURE/)
  await assert.rejects(updateHeader(bytes, plan.version, plan.assets), /SIGNATURE/)
  for (const profile of Object.values(plan.variants)) {
    const scripts = await commands()
    const updates = await prepareUpdates(scripts, old, plan.version, await digest(profile.manifest), profile.launcher, plan.key)
    assert.ok(updates.length > 1)
    for (const command of [scripts.probe, ...updates.flatMap(u => [u.check, u.publish, u.cleanup])]) {
      const input = command.replaceAll('@TMP@', '/tmp/air-usb.123456').replaceAll('@SPACE@', '25000')
        .replaceAll('@LAUNCHER@', 'f'.repeat(64)).replaceAll('@HEADER@', 'a'.repeat(64))
      assert.doesNotMatch(input, /@[A-Z]+@/)
      assert.ok(Buffer.byteLength(input) < 4000)
      assert.equal(spawnSync('sh', ['-n'], { input }).status, 0)
    }
  }

  // Model only the original startup digest with a synthetic file. Use the
  // published ARM files and receipt for the actual download and upload.
  const original = Buffer.from('#!/bin/sh\ntrue\n')
  const app = Object.keys(plan.variants)[0]
  plan.variants[app].original = await sha(original)
  const scripts = await commands()
  for (const fault of ['none', 'upload', 'header', 'lost']) {
    const log = []
    const adb = {
      async startup() { return original },
      async checked(cmd) {
        log.push(cmd)
        if (cmd === plan.hardware) return app
        if (cmd === plan.state) return 'kept'
        if (cmd === scripts.probe) return old
        if (cmd === plan.co2) return 'co2_type=2'
        if (cmd === plan.allocate) return '/tmp/air-usb.abc123'
        if (cmd.includes('ln .usb-install install') && fault === 'lost') throw Error('USB_LOST')
        return ''
      },
      async upload(tmp, files) {
        if (fault === 'upload') throw Error('USB_LOST')
        assert.deepEqual(files.get('signed'), header)
        assert.deepEqual(Array.from(files.keys()).sort(),
          ['air-display','air-service','appliance-guard.sh','launcher','manifest','original','signed'])
      },
    }
    const current = await inspect(adb, plan, commands)
    assert.equal(current.state, 'update')
    assert.equal(current.onDevice, false)
    const result = install(adb, plan, current, name => name === 'header' && fault === 'header' ? bytes : load(name), () => {})
    if (fault === 'header') await assert.rejects(result, /SIGNATURE/)
    else if (fault === 'upload') await assert.rejects(result, /USB_LOST/)
    else assert.equal(await result, fault === 'lost' ? 'unknown' : 'requested')
    assert.equal(log.filter(c => c.includes('ln .usb-install install')).length, ['none', 'lost'].includes(fault) ? 1 : 0)
    assert.ok(!log.some(c => c.includes('/sbin/reboot') || c.includes('--setup-station')))
    if (fault === 'header') assert.ok(!log.includes(plan.allocate))
  }
})

// All paths are redirected into a private fixture. No ADB process or device.
test('USB publish leaves the current pair, history and settings untouched until the supervisor takes over', async t => {
  const scripts = source
  const root = mkdtempSync(join(tmpdir(), 'usb-test-'))
  t.after(() => rmSync(root, { recursive: true, force: true }))
  const file = path => join(root, path)
  const put = (path, text) => writeFileSync(file(path), text, { mode: 0o700 })
  const get = path => readFileSync(file(path), 'utf8')
  for (const dir of ['appliance', 'ota', 'tmp', 'control', 'battery']) mkdirSync(file(dir))
  for (const f of ['settings', 'history']) put(f, f)
  for (const f of ['ready', 'ota']) put('control/' + f, '')
  put('battery/status','Charging\n')
  put('battery/capacity','96\n')
  for (const f of ['watch', 'dispatcher', 'public.key', 'original']) put('ota/' + f, f)
  linkSync(file('ota/dispatcher'), file('start.sh'))
  async function bundle(folder, version) {
    let manifest = ''
    for (const name of ['original','air-display','air-service','appliance-guard.sh']) {
      const value = name.startsWith('air-') ? name + version : name
      put(folder + '/' + name, value)
      manifest += await digest(value) + '  ' + name + '\n'
    }
    put(folder + '/manifest', manifest)
    put(folder + '/launcher', 'true')
    return digest(manifest)
  }
  const active = await bundle('appliance', 'old')
  const next = await bundle('tmp', 'new')
  put('appliance/keep','')
  put('ota/active',active + '\n')
  put('tmp/signed','receipt')
  // Power or the cable can go before any command that writes.
  const prelude = cut => 'umask 077\nn=0\nstep() { n=$((n+1)); test "$n" -ne ' + cut + ' || kill -9 $$; }\nsync() { step; }\n' +
    ['cp', 'mv', 'rm', 'rmdir', 'ln', 'mkdir', 'chmod'].map(c => `${c}() { step; command ${c} "$@"; }\n`).join('')
  const run = async (ok, cut = 0) => {
    const script = scripts.check + '\n' + scripts.publish
    const input = script.replaceAll('/data/.local-air',root).replaceAll('/tmp/air-appliance',file('control'))
      .replaceAll('/data/etc/init.d/start.sh',file('start.sh')).replaceAll('/sys/class/power_supply/battery',file('battery'))
      .replaceAll('df -k /data', "printf 'header\\na b c 99999\\n'").replaceAll('@TMP@',file('tmp'))
      .replaceAll('@OLD@',active).replaceAll('@NEW@',next).replaceAll('@SEQUENCE@','2008').replaceAll('@SPACE@','25000')
      .replaceAll('@WATCH@',await digest('watch')).replaceAll('@DISPATCHER@',await digest('dispatcher'))
      .replaceAll('@KEY@',await digest('public.key')).replaceAll('@LAUNCHER@',await digest('true'))
      .replaceAll('@HEADER@',await digest('receipt'))
    assert.doesNotMatch(input, /@[A-Z]+@|\/data\/|\/sys\//)
    const result = spawnSync('sh', ['-e'], {cwd: root, input: prelude(cut) + input, encoding:'utf8'})
    const done = result.status === 0
    if (cut) assert.ok(done || result.signal === 'SIGKILL', result.stderr)
    else {
      assert.equal(done, ok, result.stderr)
      assert.equal(existsSync(file('ota/install')), ok)
    }
    assert.equal(get('appliance/air-display'), 'air-displayold')
    assert.equal(get('ota/active'), active + '\n')
    assert.equal(get('history'), 'history')
    assert.equal(get('settings'), 'settings')
    assert.equal(get('start.sh'), 'dispatcher')
    return done
  }
  put('battery/capacity','49')
  await run(false)
  put('battery/capacity','96')
  put('ota/result','rolled_back 2008\n')
  await run(false)
  put('ota/result','installed 2007\n')
  for (const name of ['trial','previous','incoming','disabled']) {
    put('ota/' + name, '')
    await run(false)
    rmSync(file('ota/' + name))
  }
  symlinkSync(file('settings'), file('ota/ready'))
  await run(false)
  rmSync(file('ota/ready'))
  put('tmp/air-display', 'damaged')
  await run(false)
  put('tmp/air-display', 'air-displaynew')
  put('tmp/signed', 'wrong')
  await run(false)
  put('tmp/signed', 'receipt')
  await run(true)
  assert.equal(get('ota/ready/air-display'), 'air-displaynew')
  assert.equal(get('ota/candidate'), next + '\n')
  assert.equal(get('ota/signed'), 'receipt')
  assert.equal(get('ota/install'), '2008\n')
  // A pair downloaded over Wi-Fi and not installed gives way to this one.
  const published = () => {
    assert.equal(get('ota/ready/manifest'), get('tmp/manifest'))
    assert.equal(get('ota/ready/air-display'), 'air-displaynew')
    assert.equal(get('ota/signed'), 'receipt')
    assert.equal(get('ota/candidate'), next + '\n')
  }
  const download = async () => {
    for (const f of ['ready', 'install', '.usb-install', '.usb-next', 'signed', 'candidate']) {
      rmSync(file('ota/' + f), { recursive: true, force: true })
    }
    mkdirSync(file('ota/ready'))
    await bundle('ota/ready', 'downloaded')
    put('ota/ready/keep', '')
    put('ota/signed', 'downloaded receipt')
  }
  await download()
  await run(true)
  published()

  let cut = 1
  for (; ; cut++) {
    await download()
    const done = await run(true, cut)
    if (existsSync(file('ota/install'))) published()
    else {
      // The panel must never see the receipt of one pair next to another.
      if (existsSync(file('ota/signed')) && get('ota/signed') === 'downloaded receipt') {
        assert.equal(get('ota/ready/air-display'), 'air-displaydownloaded')
      }
      await run(true)
      published()
    }
    if (done) break
  }
  assert.ok(cut > 15, String(cut))
})
