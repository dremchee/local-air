// Legacy ADB over an already claimed USB interface. Only one sync: stream,
// only RECV. The owner closes the device even on an invalid packet or timeout.
export type AdbTransport = {
  transferIn(endpoint: number, length: number): Promise<{ status: string; data?: DataView | null }>
  transferOut(endpoint: number, data: Uint8Array): Promise<{ status: string; bytesWritten: number }>
}

const VERSION = 0x01000000
const MAX_PACKET = 4096
const MAX_FILE = 64 * 1024
const LOCAL = 1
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

export async function readStartup(
  device: AdbTransport,
  input: number,
  output: number,
  original: boolean,
  known?: (data: Uint8Array) => boolean | Promise<boolean>,
): Promise<Uint8Array> {
  check([input, output].every(n => Number.isInteger(n) && n >= 1 && n <= 15))
  const deadline = performance.now() + 12_000
  async function bounded<T>(start: () => Promise<T>): Promise<T> {
    const ms = Math.min(3000, deadline - performance.now())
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

  async function receive(expected: 'CNXN' | 'OKAY' | 'WRTE', peer?: number) {
    const header = new DataView((await read(24)).buffer)
    const command = header.getUint32(0, true)
    const a = header.getUint32(4, true)
    const b = header.getUint32(8, true)
    const length = header.getUint32(12, true)
    check(header.getUint32(20, true) === (~command >>> 0) && length <= MAX_PACKET)
    if (command === tag('AUTH')) throw new Error('ADB_AUTH')
    check(command === tag(expected))
    if (expected === 'CNXN') {
      check(a === VERSION && b >= 64 && length > 0)
    } else {
      check(a !== 0 && (peer === undefined || a === peer) && b === LOCAL)
      check(expected === 'OKAY' ? length === 0 : length > 0)
    }
    const data = await read(length)
    check(checksum(data) === header.getUint32(16, true))
    return { a, data }
  }

  await send('CNXN', VERSION, MAX_PACKET, encode('host::\0'))
  const hello = await receive('CNXN')
  check(new TextDecoder().decode(hello.data).startsWith('device:'))
  await send('OPEN', LOCAL, 0, encode('sync:\0'))
  const { a: peer } = await receive('OKAY')

  async function pull(saved: boolean) {
    const path = encode(saved ? '/data/.local-air/appliance/original' : '/data/etc/init.d/start.sh')
    const request = new Uint8Array(8 + path.length)
    const view = new DataView(request.buffer)
    view.setUint32(0, tag('RECV'), true)
    view.setUint32(4, path.length, true)
    request.set(path, 8)
    await send('WRTE', LOCAL, peer, request)
    await receive('OKAY', peer)
    const file = new SyncFile()
    for (;;) {
      const packet = await receive('WRTE', peer)
      const result = file.consume(packet.data)
      await send('OKAY', LOCAL, peer)
      if (result) return result
    }
  }

  let data = await pull(original)
  let accepted = !known || await bounded(async () => known(data))
  if (!accepted && !original && known) {
    data = await pull(true)
    accepted = await bounded(async () => known(data))
  }
  await send('CLSE', LOCAL, peer)
  if (!accepted) throw new Error('ADB_UNKNOWN')
  return data
}
