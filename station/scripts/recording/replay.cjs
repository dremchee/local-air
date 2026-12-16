// Node.js 6 reference for the memory comparison on CGS1.
'use strict'
const fs = require('fs')
const buf = Buffer.alloc(8192 + 12)
let n = 0, sum = 0, rest = 0
for (;;) {
  const size = fs.readSync(0, buf, rest, 8192, null)
  if (size === 0) break
  const end = rest + size
  let i = 0
  for (; i + 13 <= end; i += 13) {
    if (buf[i] !== 254 || buf[i + 1] !== 4 || buf[i + 2] !== 8) throw Error('frame')
    let crc = 65535
    for (let j = i; j < i + 11; j++) {
      crc ^= buf[j]
      for (let bit = 0; bit < 8; bit++) crc = (crc >>> 1) ^ ((crc & 1) ? 40961 : 0)
    }
    if (crc !== buf.readUInt16LE(i + 11)) throw Error('checksum')
    if (buf.readUInt16BE(i + 3)) throw Error('sensor')
    sum += buf.readUInt16BE(i + 9)
    n++
  }
  rest = end - i
  buf.copy(buf, 0, i, end)
}
if (rest) throw Error('truncated')
console.log(n, sum)
if (process.argv[2] === '--hold') setTimeout(function () {}, 2000)
