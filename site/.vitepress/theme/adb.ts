// Legacy ADB. One outstanding stream and one packet in flight at a time.
export type AdbTransport = {
  transferIn(endpoint: number, length: number): Promise<{ status: string; data?: DataView | null }>
  transferOut(endpoint: number, data: Uint8Array): Promise<{ status: string; bytesWritten: number }>
}

const VERSION = 0x01000000
const MAX_PACKET = 4096
const MAX_FILE = 64 * 1024
const UPLOAD_NAMES = new Set([
  'original', 'air-service', 'air-display',
  // Already signed USB plans through v0.2.5.
  'local-air', 'appliance-guard.sh', 'manifest', 'launcher',
  'dispatcher', 'watch', 'public.key', 'signed',
])
const encode = (text: string) => new TextEncoder().encode(text)
const tag = (name: string) => new DataView(encode(name).buffer).getUint32(0, true)
const checksum = (data: Uint8Array) => data.reduce((sum, byte) => sum + byte, 0)
const EMPTY = new Uint8Array(0)

function check(ok: boolean): asserts ok {
  if (!ok) throw new Error('ADB_PROTOCOL')
}

// SYNC records are a byte stream: a WRTE may contain several records,
// part of a header or only the middle of a 64 KiB DATA body.
class SyncFile {
  private file = new Uint8Array(MAX_FILE)
  private header = new Uint8Array(8)
  private filled = 0
  private used = 0
  private remaining = 0

  consume(packet: Uint8Array): Uint8Array | undefined {
    let offset = 0
    while (offset < packet.length) {
      if (this.remaining) {
        const count = Math.min(this.remaining, packet.length - offset)
        this.file.set(packet.subarray(offset, offset + count), this.used)
        this.used += count
        this.remaining -= count
        offset += count
        continue
      }
      const count = Math.min(8 - this.filled, packet.length - offset)
      this.header.set(packet.subarray(offset, offset + count), this.filled)
      offset += count
      this.filled += count
      if (this.filled < 8) continue
      this.filled = 0
      const record = new DataView(this.header.buffer)
      const id = record.getUint32(0, true)
      const size = record.getUint32(4, true)
      if (id === tag('FAIL')) throw new Error('ADB_RECV')
      if (id === tag('DONE')) {
        check(size === 0 && offset === packet.length && this.used > 0)
        return this.file.slice(0, this.used)
      }
      check(id === tag('DATA') && size > 0 && size <= MAX_FILE - this.used)
      this.remaining = size
    }
  }
}

export async function connectAdb(device: AdbTransport, input: number, output: number) {
  let local = 0
  let peer = 0
  let deadline = performance.now() + 12000
  let packetTimeout = 3000
  check([input, output].every(n => Number.isInteger(n) && n >= 1 && n <= 15))
  async function bounded<T>(start: () => Promise<T>): Promise<T> {
    const ms = Math.min(packetTimeout, deadline - performance.now())
    if (ms <= 0) throw new Error('ADB_TIMEOUT')
    let timer: ReturnType<typeof setTimeout> | undefined
    const timeout = new Promise<never>((_, reject) => {
      timer = setTimeout(() => reject(new Error('ADB_TIMEOUT')), ms)
    })
    try {
      return await Promise.race([start(), timeout])
    } finally {
      clearTimeout(timer)
    }
  }

  async function write(data: Uint8Array) {
    const out = await bounded(() => device.transferOut(output, data))
    check(out.status === 'ok' && out.bytesWritten === data.length)
  }

  async function send(name: 'CNXN' | 'OPEN' | 'WRTE' | 'OKAY' | 'CLSE', a: number, b: number, data = EMPTY) {
    const command = tag(name)
    const header = new DataView(new ArrayBuffer(24))
    const words = [command, a, b, data.length, checksum(data), ~command]
    words.forEach((n, i) => header.setUint32(i * 4, n, true))
    await write(new Uint8Array(header.buffer))
    if (data.length) await write(data)
  }

  async function read(length: number) {
    const result = new Uint8Array(length)
    let offset = 0
    let empty = false
    while (offset < length) {
      const part = await bounded(() => device.transferIn(input, length - offset))
      const data = part.data
      if (part.status !== 'ok' || !data) throw new Error('ADB_PROTOCOL')
      // A bulk transfer ending on a packet boundary may have one trailing ZLP.
      check(data.byteLength <= length - offset && (!empty || data.byteLength > 0))
      empty = data.byteLength === 0
      result.set(new Uint8Array(data.buffer, data.byteOffset, data.byteLength), offset)
      offset += data.byteLength
    }
    return result
  }

  async function receive(expected: 'CNXN' | 'OKAY' | 'WRTE' | 'CLSE' | 'shell', remote?: number): Promise<{a: number; b: number; data: Uint8Array; closed: boolean}> {
    const header = new DataView((await read(24)).buffer)
    const command = header.getUint32(0, true)
    const a = header.getUint32(4, true)
    const b = header.getUint32(8, true)
    const length = header.getUint32(12, true)
    check(header.getUint32(20, true) === (~command >>> 0) && length <= MAX_PACKET)
    if (command === tag('AUTH')) throw new Error('ADB_AUTH')
    const closed = command === tag('CLSE')
    check(expected === 'shell' ? closed || command === tag('WRTE') : command === tag(expected))
    if (expected === 'CNXN') {
      check(a === VERSION && b >= 64 && length > 0)
    } else {
      // The CGS1 adbd closes a finished stream with local-id 0.
      const sender = closed && a === 0 ? remote ?? peer : a
      check(sender !== 0 && (!remote || sender === remote) && b === local)
      check(expected === 'OKAY' || closed ? length === 0 : length > 0)
    }
    const data = await read(length)
    check(checksum(data) === header.getUint32(16, true))
    return { a, b, data, closed }
  }

  await send('CNXN', VERSION, MAX_PACKET, encode('host::\0'))
  const hello = await receive('CNXN')
  check(new TextDecoder().decode(hello.data).startsWith('device:'))
  const limit = Math.min(MAX_PACKET, hello.b)
  async function open(service: string, seconds: number) {
    deadline = performance.now() + seconds * 1000
    packetTimeout = seconds === 12 ? 3000 : 30000
    const name = encode(service + '\0')
    check(name.byteLength <= limit)
    await send('OPEN', ++local, 0, name)
    peer = (await receive('OKAY')).a
  }
  async function writeRecord(kind: string, data: Uint8Array = EMPTY, size = data.byteLength) {
    check(data.length + 8 <= limit)
    const request = new Uint8Array(8 + data.length)
    const view = new DataView(request.buffer)
    view.setUint32(0, tag(kind), true)
    view.setUint32(4, size, true)
    request.set(data, 8)
    await send('WRTE', local, peer, request)
    await receive('OKAY', peer)
  }
  async function finishSync() {
    // Let the stock file service finish before closing its ADB stream.
    // Closing directly after DONE can disconnect the CGS1 from USB.
    await writeRecord('QUIT')
    await receive('CLSE', peer)
    await send('CLSE', local, peer)
  }
  async function pull(saved: boolean) {
    const path = encode(saved ? '/data/.local-air/appliance/original' : '/data/etc/init.d/start.sh')
    await writeRecord('RECV', path)
    const file = new SyncFile()
    for (;;) {
      const packet = await receive('WRTE', peer)
      const result = file.consume(packet.data)
      await send('OKAY', local, peer)
      if (result) return result
    }
  }

  async function startup(original: boolean, known?: (data: Uint8Array) => boolean | Promise<boolean>) {
    await open('sync:', 12)
    let data = await pull(original)
    let accepted = !known || await bounded(async () => known(data))
    if (!accepted && !original && known) {
      data = await pull(true)
      accepted = await bounded(async () => known(data))
    }
    await finishSync()
    if (!accepted) throw new Error('ADB_UNKNOWN')
    return data
  }

  // Only called with the verified release plan. Never accept UI text as a command.
  async function checked(script: string) {
    check(!script.includes('\0') && !/@[A-Z]+@/.test(script))
    await open('shell:set -e\numask 077\n' + script + '\necho\necho VERIFIED', 60)
    const decoder = new TextDecoder('utf-8', { fatal: true })
    let text = ''
    for (;;) {
      const packet = await receive('shell', peer)
      if (packet.closed) break
      text += decoder.decode(packet.data, { stream: true })
      check(text.length <= 2 * 1024 * 1024)
      await send('OKAY', local, peer)
    }
    await send('CLSE', local, peer)
    const result = (text + decoder.decode()).replaceAll('\r\n', '\n').trim()
    if (result !== 'VERIFIED' && !result.endsWith('\nVERIFIED')) throw new Error('CHECK')
    return result.slice(0, -8).trim()
  }

  async function upload(tmp: string, files: Map<string, Uint8Array>, progress: (bytes: number) => void) {
    check(/^\/tmp\/air-usb\.[a-zA-Z0-9]{6}$/.test(tmp))
    const entries = [...files]
    check(entries.every(([name]) => UPLOAD_NAMES.has(name)))
    await open('sync:', 240)
    let sent = 0
    for (const [name, data] of entries) {
      await writeRecord('SEND', encode(tmp + '/' + name + ',33152'))
      // Leave one byte free so full chunks end in a short USB packet.
      for (let offset = 0; offset < data.length;) {
        const part = data.subarray(offset, offset + limit - 9)
        await writeRecord('DATA', part)
        offset += part.length
        sent += part.length
        progress(sent)
      }
      await writeRecord('DONE', EMPTY, Math.floor(Date.now() / 1000))
      const status = new Uint8Array(8)
      for (let pos = 0; pos < status.length;) {
        const packet = await receive('WRTE', peer)
        check(pos + packet.data.length <= status.length)
        status.set(packet.data, pos)
        pos += packet.data.length
        await send('OKAY', local, peer)
      }
      const view = new DataView(status.buffer)
      check(view.getUint32(0, true) === tag('OKAY') && view.getUint32(4, true) === 0)
    }
    await finishSync()
  }
  return { startup, checked, upload }
}

export async function readStartup(
  device: AdbTransport,
  input: number,
  output: number,
  original: boolean,
  known?: (data: Uint8Array) => boolean | Promise<boolean>,
): Promise<Uint8Array> {
  return (await connectAdb(device, input, output)).startup(original, known)
}
