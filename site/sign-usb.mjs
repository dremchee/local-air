// Offline release step. Review the generated plan and ARM hashes first.
// A new release gets a new pin. No private key is exported or deployed.
import { readFileSync, writeFileSync } from 'node:fs'
import { generateKeyPairSync, sign } from 'node:crypto'
const { privateKey, publicKey } = generateKeyPairSync('ed25519')
const data = readFileSync(new URL('./content/public/usb/plan.json', import.meta.url))
const signature = sign(null, data, privateKey).toString('base64')
const key = publicKey.export({ format: 'der', type: 'spki' }).toString('base64')
writeFileSync(new URL('./.vitepress/theme/usb-pin.ts', import.meta.url),
  `// Generated offline by sign-usb.mjs after review. Independent of OTA keys.
export const key = '${key}'
export const signature = '${signature}'
`)
