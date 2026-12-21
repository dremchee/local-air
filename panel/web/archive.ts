// Reads an add-on archive made by `lair pack`: a ZIP of a few small text files.
// The browser unpacks it, so the panel receives the same files as from a folder.

const END = 0x06054b50;
const ENTRY = 0x02014b50;
const END_BYTES = 22;
const ENTRY_BYTES = 46;
const LOCAL_BYTES = 30;

function crc32(bytes: Uint8Array): number {
  let crc = ~0;
  for (const byte of bytes) {
    crc ^= byte;
    for (let bit = 0; bit < 8; bit++) crc = (crc >>> 1) ^ (crc & 1 ? 0xedb88320 : 0);
  }
  return ~crc >>> 0;
}

/** Inflate `data`, which must give exactly `size` bytes. */
async function inflate(data: Uint8Array<ArrayBuffer>, size: number): Promise<Uint8Array | null> {
  const reader = new Blob([data]).stream().pipeThrough(new DecompressionStream('deflate-raw')).getReader();
  const result = new Uint8Array(size);
  let length = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) return length === size ? result : null;
    if (length + value.length > size) {
      await reader.cancel();
      return null;
    }
    result.set(value, length);
    length += value.length;
  }
}

/** The files of an archive by their path, null when it is not one or is damaged. */
export async function readArchive(file: Blob, limit: number): Promise<Record<string, string> | null> {
  if (file.size > 2 * limit) return null;
  try {
    const bytes = new Uint8Array(await file.arrayBuffer());
    const view = new DataView(bytes.buffer);
    let end = bytes.length - END_BYTES;
    while (end >= 0 && view.getUint32(end, true) !== END) end--;
    if (end < 0) return null;
    const text = new TextDecoder('utf-8', { fatal: true });
    const files: Record<string, string> = {};
    let at = view.getUint32(end + 16, true);
    let total = 0;
    for (let left = view.getUint16(end + 10, true); left > 0; left--) {
      if (view.getUint32(at, true) !== ENTRY) return null;
      const method = view.getUint16(at + 10, true);
      const crc = view.getUint32(at + 16, true);
      const packed = view.getUint32(at + 20, true);
      const size = view.getUint32(at + 24, true);
      const name = view.getUint16(at + 28, true);
      const local = view.getUint32(at + 42, true);
      const path = text.decode(bytes.subarray(at + ENTRY_BYTES, at + ENTRY_BYTES + name));
      at += ENTRY_BYTES + name + view.getUint16(at + 30, true) + view.getUint16(at + 32, true);
      if (path.endsWith('/')) continue;
      total += size;
      if (total > limit) return null;
      const start = local + LOCAL_BYTES + view.getUint16(local + 26, true) + view.getUint16(local + 28, true);
      const data = bytes.subarray(start, start + packed);
      const content = method === 8 ? await inflate(data, size) : method === 0 ? data : null;
      if (!content || content.length !== size || crc32(content) !== crc) return null;
      files[path] = text.decode(content);
    }
    return 'manifest.json' in files ? files : null;
  } catch {
    // An offset outside the file, bytes that do not inflate or are not text.
    return null;
  }
}
