<script setup lang="ts">
import { useData } from 'vitepress'
import { usbCopy, type Message } from './usb-copy'
import { computed, onMounted, shallowRef } from 'vue'
import { readStartup, type AdbTransport } from './adb'

type Alternate = {
  interfaceClass: number
  interfaceSubclass: number
  interfaceProtocol: number
  endpoints: { type: string; direction: string; endpointNumber: number }[]
}
type Device = AdbTransport & {
  serialNumber?: string
  open(): Promise<void>
  close(): Promise<void>
  configuration: { interfaces: { interfaceNumber: number; alternate: Alternate }[] } | null
  claimInterface(n: number): Promise<void>
  releaseInterface(n: number): Promise<void>
}
const filter = { vendorId: 0x2207, productId: 0x0006, classCode: 0xff, subclassCode: 0x42, protocolCode: 1 }
type USB = { requestDevice(options: { filters: (typeof filter)[] }): Promise<Device> }
const usb = shallowRef<USB>()
const busy = shallowRef<'backup' | 'probe'>()
const { localeIndex } = useData()
const copy = computed(() => localeIndex.value === 'ru' ? usbCopy.ru : usbCopy.en)
const result = shallowRef<Message>()
const saved = shallowRef<{ name: string; hash: string }>()
// OEM launchers accepted by tools/appliance/src/{usb,lib}.rs.
const known = new Set([
  'c38d532b44f02922aa850c247f0ddd227265c7873a35a20e9ac71ac21b9627e6',
  'c5fb99932f7095604278fd0634f3597f3678cff841ae8433438164a3ffd69a70',
])

onMounted(() => {
  if (window.isSecureContext) usb.value = (navigator as Navigator & { usb?: USB }).usb
  if (!usb.value) result.value = 'unavailable'
})

function adb(a: Alternate) {
  return a.interfaceClass === filter.classCode && a.interfaceSubclass === filter.subclassCode &&
    a.interfaceProtocol === filter.protocolCode &&
    ['in', 'out'].every(dir => a.endpoints.some(ep => ep.type === 'bulk' && ep.direction === dir))
}

async function sha(bytes: Uint8Array) {
  const hash = await crypto.subtle.digest('SHA-256', new Uint8Array(bytes))
  return Array.from(new Uint8Array(hash), n => n.toString(16).padStart(2, '0')).join('')
}

async function backup(device: Device, alt: Alternate) {
  const serial = device.serialNumber
  if (!serial || serial === 'unknown' || !/^[A-Za-z0-9_.-]{4,128}$/.test(serial) || /^0+$/.test(serial))
    throw new Error('SERIAL')
  const ep = (dir: string) => alt.endpoints.find(e => e.type === 'bulk' && e.direction === dir)!.endpointNumber
  result.value = 'reading'
  const data = await readStartup(device, ep('in'), ep('out'), false, async bytes => known.has(await sha(bytes)))
  const hash = await sha(data)
  if (!known.has(hash)) throw new Error('ADB_UNKNOWN')
  const id = await sha(new TextEncoder().encode(serial))
  const name = `cgs1-start-${id}.sh`
  const url = URL.createObjectURL(new Blob([new Uint8Array(data)], { type: 'application/octet-stream' }))
  const a = document.createElement('a')
  a.href = url
  a.download = name
  document.body.append(a)
  a.click()
  a.remove()
  setTimeout(() => URL.revokeObjectURL(url), 60000)
  saved.value = { name, hash }
  result.value = 'saved'
}

function errorMessage(error: unknown): Message {
  if (error instanceof DOMException && error.name === 'NotFoundError') return 'cancelled'
  if (error instanceof Error && Object.hasOwn(usbCopy.en, error.message)) return error.message as Message
  return 'access'
}

async function connect(action: 'backup' | 'probe') {
  if (!usb.value || busy.value) return
  busy.value = action
  saved.value = undefined
  result.value = 'select'
  let device: Device | undefined
  try {
    device = await usb.value.requestDevice({ filters: [filter] })
    await device.open()
    const channel = device.configuration?.interfaces.find(port => adb(port.alternate))
    if (!channel) {
      result.value = 'missing'
      return
    }
    await device.claimInterface(channel.interfaceNumber)
    try {
      if (action === 'backup') await backup(device, channel.alternate)
      else result.value = 'connected'
    } finally {
      await device.releaseInterface(channel.interfaceNumber).catch(() => {})
    }
  } catch (error) {
    result.value = errorMessage(error)
  } finally {
    await device?.close().catch(() => {})
    busy.value = undefined
  }
}
</script>

<template>
  <section class="usb-probe" aria-label="WebUSB">
    <strong>{{ copy.title }}</strong>
    <p>{{ copy.summary }}</p>
    <div class="actions">
      <button type="button" :disabled="!usb || !!busy" @click="connect('backup')">{{ busy === 'backup' ? copy.downloading : copy.download }}</button>
      <button type="button" class="secondary" :disabled="!usb || !!busy" @click="connect('probe')">{{ busy === 'probe' ? copy.checking : copy.probe }}</button>
    </div>
    <p v-if="result" role="status">{{ copy[result] }}</p>
    <details v-if="saved">
      <summary>{{ copy.details }}</summary>
      <code>{{ saved.name }}</code>
      <code>{{ saved.hash }}</code>
    </details>
  </section>
</template>

<style scoped>
.usb-probe { margin: 20px 0; padding: 20px; border: 1px solid var(--vp-c-divider); border-radius: 14px; }
.usb-probe p { margin: 8px 0 14px; color: var(--vp-c-text-2); }
.usb-probe p:last-child { margin-bottom: 0; }
.actions { display: flex; flex-wrap: wrap; gap: 10px; }
button { background: var(--vp-button-brand-bg); color: var(--vp-button-brand-text); border-radius: 24px; padding: 10px 18px; font-weight: 600; }
button:hover { background: var(--vp-button-brand-hover-bg); }
.secondary { background: var(--vp-c-default-soft); color: var(--vp-c-text-1); }
.secondary:hover { background: var(--vp-c-default-3); }
button:disabled { opacity: .55; cursor: default; }
summary { cursor: pointer; }
code { display: block; overflow-wrap: anywhere; margin-top: 8px; }
</style>
