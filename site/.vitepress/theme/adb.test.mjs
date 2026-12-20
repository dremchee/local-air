import assert from 'node:assert/strict'
import test from 'node:test'
import { connectAdb, readStartup } from './adb.ts'

const start = '/data/etc/init.d/start.sh'
const saved = '/data/.local-air/appliance/original'

function packet(command, a, b, body = '') {
  const bytes = Buffer.from(body)
  const header = Buffer.alloc(24)
  header.write(command)
  header.writeUInt32LE(a, 4)
  header.writeUInt32LE(b, 8)
  header.writeUInt32LE(bytes.length, 12)
  header.writeUInt32LE(bytes.reduce((s, n) => s + n, 0), 16)
  header.writeUInt32LE(0xffffffff - header.readUInt32LE(0), 20)
  return bytes.length ? [header, bytes] : [header]
}

function record(name, data = '', size = data.length) {
  const header = Buffer.alloc(8)
  header.write(name)
  header.writeUInt32LE(size, 4)
  return Buffer.concat([header, Buffer.from(data)])
}

const hello = packet('CNXN', 0x01000000, 4096, 'device::\0')
const ready = packet('OKAY', 37, 1)
const incoming = body => packet('WRTE', 37, 1, body)
const file = body => incoming(Buffer.concat([record('DATA', body), record('DONE')]))
const connect = [...packet('CNXN', 0x01000000, 4096, 'host::\0'), ...packet('OPEN', 1, 0, 'sync:\0')]
const request = path => packet('WRTE', 1, 37, record('RECV', path))
const ack = packet('OKAY', 1, 37)
const close = [...packet('WRTE', 1, 37, record('QUIT')), ...packet('CLSE', 1, 37)]
const finish = [...ready, ...packet('CLSE', 0, 1)]

function usb(stream, fragment = 4096) {
  const written = []
  return {
    written,
    async transferOut(ep, bytes) {
      assert.equal(ep, 2)
      written.push(Buffer.from(bytes))
      return { status: 'ok', bytesWritten: bytes.length }
    },
    async transferIn(ep, size) {
      assert.equal(ep, 1)
      assert.ok(size > 0 && size <= 4096)
      if (!stream.length) return { status: 'stall' }
      const buffer = stream[0]
      const n = Math.min(fragment, size, buffer.length)
      if (n === buffer.length) stream.shift()
      else stream[0] = buffer.subarray(n)
      return { status: 'ok', data: new DataView(buffer.buffer, buffer.byteOffset, n) }
    },
  }
}

test('only the two fixed RECV paths can be sent, with one connection and one stream', async () => {
  const device = usb([...hello, ...ready, ...ready, ...file('hook'), ...ready, ...file('stock'), ...finish], 3)
  const data = await readStartup(device, 1, 2, false, async bytes => Buffer.from(bytes).toString() === 'stock')
  assert.equal(Buffer.from(data).toString(), 'stock')
  assert.deepEqual(device.written, [...connect, ...request(start), ...ack, ...request(saved), ...ack, ...close])
})

test('an accepted startup needs no fallback, and unknown content is refused', async () => {
  const first = usb([...hello, ...ready, ...ready, ...file('original'), ...finish])
  await readStartup(first, 1, 2, false, () => true)
  assert.deepEqual(first.written, [...connect, ...request(start), ...ack, ...close])
  const both = usb([...hello, ...ready, ...ready, ...file('x'), ...ready, ...file('y'), ...finish])
  await assert.rejects(readStartup(both, 1, 2, false, () => false), /ADB_UNKNOWN/)
  assert.deepEqual(both.written, [...connect, ...request(start), ...ack, ...request(saved), ...ack, ...close])
})

test('finish SYNC before opening the next shell on the stock CGS1', async () => {
  const device = usb([...hello, ...ready, ...ready, ...file('stock'), ...finish,
    ...packet('OKAY', 40, 2), ...packet('WRTE', 40, 2, 'fresh\r\nVERIFIED\r\n'), ...packet('CLSE', 0, 2)])
  const adb = await connectAdb(device, 1, 2)
  await adb.startup(false)
  assert.deepEqual(device.written.slice(-3), close)
  assert.equal(await adb.checked('echo fresh'), 'fresh')
})

test('incomplete or mismatched SYNC shutdown cannot complete a backup', async () => {
  for (const end of [[], ready, [...ready, ...packet('CLSE', 38, 1)], [...ready, ...packet('CLSE', 0, 2)]]) {
    const device = usb([...hello, ...ready, ...ready, ...file('stock'), ...end])
    await assert.rejects(readStartup(device, 1, 2, false), /ADB_PROTOCOL/)
  }
})

test('a split SYNC header, multiple records, a USB ZLP and exactly 64 KiB', async () => {
  const input = Buffer.alloc(65536, 0xf3)
  const records = Buffer.concat([record('DATA', input.subarray(0, 5)), record('DATA', input.subarray(5)), record('DONE')])
  const stream = [...hello, ...ready, ...ready, ...incoming(records.subarray(0, 2)), Buffer.alloc(0)]
  for (let pos = 2; pos < records.length; pos += 4096) stream.push(...incoming(records.subarray(pos, pos + 4096)))
  stream.push(...finish)
  const device = usb(stream)
  assert.deepEqual(Buffer.from(await readStartup(device, 1, 2, true)), input)
  assert.deepEqual(device.written, [...connect, ...request(saved), ...Array(18).fill(ack[0]), ...close])
})

test('AUTH ends the handshake without credentials or opening a service', async () => {
  const device = usb(packet('AUTH', 1, 0, Buffer.alloc(20)))
  await assert.rejects(readStartup(device, 1, 2, false), /ADB_AUTH/)
  assert.deepEqual(device.written, connect.slice(0, 2))
})

test('malformed ADB headers, failed transfers and mismatched peers never return a file', async () => {
  for (const offset of [16, 20]) {
    const bad = Buffer.from(hello[0])
    bad[offset] ^= 1
    await assert.rejects(readStartup(usb([bad, hello[1]]), 1, 2, false), /ADB_PROTOCOL/)
  }
  for (const stream of [
    packet('CNXN', 0x01000000, 4096, Buffer.alloc(4097)),
    [...hello, ...packet('OKAY', 0, 1)],
    [...hello, ...ready, ...packet('OKAY', 37, 2)],
    [...hello, ...ready, ...ready, ...packet('WRTE', 38, 1, 'x')],
    [...hello, ...ready, ...ready, ...packet('CLSE', 37, 1)],
    [Buffer.alloc(0), Buffer.alloc(0)],
    [],
  ]) await assert.rejects(readStartup(usb(stream), 1, 2, false), /ADB_PROTOCOL/)
  const out = usb([])
  out.transferOut = async () => ({status: 'ok', bytesWritten: 23})
  await assert.rejects(readStartup(out, 1, 2, false), /ADB_PROTOCOL/)
})

test('reject oversized, truncated, failed and malformed SYNC responses', async () => {
  for (const bytes of [
    record('DATA', '', 65537),
    Buffer.concat([record('DATA', 'a'), record('DATA', '', 65536)]),
    record('DATA', '', 25),
    record('FAIL', 'cannot read'),
    record('DATA'),
    record('DONE'),
    record('DENT'),
    Buffer.concat([record('DATA', 'a'), record('DONE', '', 42)]),
    Buffer.concat([record('DATA', 'a'), record('DONE'), record('DATA', 'x')]),
  ]) {
    const device = usb([...hello, ...ready, ...ready, ...incoming(bytes)])
    await assert.rejects(readStartup(device, 1, 2, false), /ADB_PROTOCOL|ADB_RECV/)
  }
})

test('a timed-out transfer cannot resume the session when it completes late', async t => {
  t.mock.timers.enable({apis: ['setTimeout']})
  let resolve
  const device = usb(hello.slice())
  device.transferOut = () => new Promise(done => { resolve = done })
  const pending = readStartup(device, 1, 2, false)
  t.mock.timers.tick(3001)
  await assert.rejects(pending, /ADB_TIMEOUT/)
  device.transferOut = async () => assert.fail('continued after timeout')
  resolve({status: 'ok', bytesWritten: 24})
  await Promise.resolve()
})

test('upload to the private RAM directory, fragment the reply, then verify the next shell stream', async () => {
  const ok = record('OKAY')
  const device = usb([...hello, ...ready, ...ready, ...ready, ...ready, ...ready,
    ...incoming(ok.subarray(0, 3)), ...incoming(ok.subarray(3)), ...ready, ...packet('CLSE', 37, 1),
    ...packet('OKAY', 40, 2), ...packet('WRTE', 40, 2, 'ok\r\n\r\nVERIFIED\r\n'), ...packet('CLSE', 40, 2)])
  const adb = await connectAdb(device, 1, 2)
  const data = Buffer.alloc(4100, 0x7f)
  const sent = []
  await adb.upload('/tmp/air-usb.123abc', new Map([['air-service', data]]), n => sent.push(n))
  assert.deepEqual(sent, [4087, 4100])
  assert.deepEqual(device.written[5], record('SEND', '/tmp/air-usb.123abc/air-service,33152'))
  assert.deepEqual(device.written[7], record('DATA', data.subarray(0, 4087)))
  assert.deepEqual(device.written[9], record('DATA', data.subarray(4087)))
  assert.equal(device.written[11].toString('ascii', 0, 4), 'DONE')
  assert.deepEqual(device.written.slice(-3), close)
  assert.equal(await adb.checked('echo ok'), 'ok')
})

test('OTA sends both scripts and the public key in one USB sync stream', async () => {
  const files = new Map([
    ['dispatcher', Buffer.alloc(10882, 1)],
    ['watch', Buffer.alloc(12249, 2)],
    ['public.key', Buffer.alloc(32, 3)],
  ])
  const stream = [...hello, ...ready]
  for (const data of files.values()) {
    stream.push(...ready) // SEND
    for (let i = 0; i < data.length; i += 4087) stream.push(...ready)
    stream.push(...ready, ...incoming(record('OKAY')))
  }
  const device = usb([...stream, ...finish])
  const adb = await connectAdb(device, 1, 2)
  await adb.upload('/tmp/air-usb.123abc', files, () => {})
  const paths = device.written.filter(b => b.toString('ascii', 0, 4) === 'SEND')
  assert.deepEqual(paths, [...files.keys()].map(name => record('SEND', '/tmp/air-usb.123abc/' + name + ',33152')))
  assert.deepEqual(device.written.slice(-3), close)
})

test('unrecognized upload names are rejected before opening a stream', async () => {
  const device = usb([...hello, ...ready])
  const adb = await connectAdb(device, 1, 2)
  for (const name of ['../dispatcher', 'watch/other', 'private.key']) {
    await assert.rejects(adb.upload('/tmp/air-usb.123abc', new Map([[name, Buffer.alloc(1)]]), () => {}), /ADB_PROTOCOL/)
  }
  assert.deepEqual(device.written, connect.slice(0, 2))
})

test('the CGS1 adbd closes a finished shell stream with local-id 0', async () => {
  const device = usb([...hello, ...packet('OKAY', 5, 1), ...packet('WRTE', 5, 1, 'abc\r\n'),
    ...packet('WRTE', 5, 1, '\r\nVERIFIED\r\n'), ...packet('CLSE', 0, 1)])
  const adb = await connectAdb(device, 1, 2)
  assert.equal(await adb.checked('echo abc'), 'abc')
})

test('incomplete shell output, failed SEND, and out-of-scope paths fail closed', async () => {
  for (const body of ['unverified', 'NOT VERIFIED', 'VERIFIED\nfailed']) {
    const device = usb([...hello, ...ready, ...incoming(body), ...packet('CLSE', 37, 1)])
    const adb = await connectAdb(device, 1, 2)
    await assert.rejects(adb.checked('echo test'), /CHECK/)
  }
  const device = usb([...hello, ...ready, ...ready, ...ready, ...ready, ...incoming(record('FAIL'))])
  const adb = await connectAdb(device, 1, 2)
  const files = new Map([['original', Buffer.from('script')]])
  await assert.rejects(adb.upload('/data', files, () => {}), /ADB_PROTOCOL/)
  await assert.rejects(adb.upload('/tmp/air-usb.123abc', files, () => {}), /ADB_PROTOCOL/)
})
