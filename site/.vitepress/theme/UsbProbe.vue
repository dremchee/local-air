<script setup lang="ts">
import { onMounted, shallowRef } from 'vue'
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
const result = shallowRef('')
const saved = shallowRef<{ name: string; hash: string }>()
// OEM launchers accepted by tools/appliance/src/{usb,lib}.rs.
const known = new Set([
  'c38d532b44f02922aa850c247f0ddd227265c7873a35a20e9ac71ac21b9627e6',
  'c5fb99932f7095604278fd0634f3597f3678cff841ae8433438164a3ffd69a70',
])

onMounted(() => {
  if (window.isSecureContext) usb.value = (navigator as Navigator & { usb?: USB }).usb
  if (!usb.value) result.value = 'Откройте страницу по HTTPS в Chrome или Edge на компьютере с поддержкой WebUSB.'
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
  result.value = 'Читаем файл запуска и проверяем контрольную сумму…'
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
  result.value = 'Копия проверена и передана браузеру. Убедитесь, что файл появился в загрузках. Сохраните его под исходным именем.'
}

function errorMessage(error: unknown) {
  if (error instanceof DOMException && error.name === 'NotFoundError')
    return 'Устройство не выбрано. Если список пуст, проверьте кабель с передачей данных.'
  const errors: Record<string, string> = {
    SERIAL: 'Не удалось определить номер устройства. Воспользуйтесь USB-установщиком.',
    ADB_AUTH: 'Прибор требует авторизацию ADB. Сохраните копию с помощью USB-установщика.',
    ADB_UNKNOWN: 'Файл запуска отличается от поддерживаемых версий. Копия не сохранена.',
    ADB_TIMEOUT: 'Прибор не ответил вовремя. Переподключите USB и повторите попытку.',
    ADB_RECV: 'Не удалось прочитать исходный запуск. Проверьте совместимость устройства.',
    ADB_PROTOCOL: 'Прибор вернул неожиданные данные. Копия не сохранена.',
  }
  return (error instanceof Error && errors[error.message]) ||
    'Нет доступа к USB. Закройте программы, использующие ADB, и проверьте разрешения системы.'
}

async function connect(action: 'backup' | 'probe') {
  if (!usb.value || busy.value) return
  busy.value = action
  saved.value = undefined
  result.value = 'Выберите прибор Rockchip в окне браузера.'
  let device: Device | undefined
  try {
    device = await usb.value.requestDevice({ filters: [filter] })
    await device.open()
    const channel = device.configuration?.interfaces.find(port => adb(port.alternate))
    if (!channel) {
      result.value = 'Активный интерфейс ADB не найден. Проверьте кабель и подключение прибора.'
      return
    }
    await device.claimInterface(channel.interfaceNumber)
    try {
      if (action === 'backup') await backup(device, channel.alternate)
      else result.value = 'Интерфейс ADB доступен. Совместимость прошивки проверит установщик.'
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
    <strong>Копия штатного запуска</strong>
    <p>Подключите CGS1 по USB и выберите Rockchip. Браузер прочитает исходный файл запуска и проверит его перед скачиванием. Данные останутся на компьютере.</p>
    <div class="actions">
      <button type="button" :disabled="!usb || !!busy" @click="connect('backup')">{{ busy === 'backup' ? 'Читаем…' : 'Скачать копию запуска' }}</button>
      <button type="button" class="secondary" :disabled="!usb || !!busy" @click="connect('probe')">{{ busy === 'probe' ? 'Проверяем…' : 'Проверить подключение' }}</button>
    </div>
    <p v-if="result" role="status">{{ result }}</p>
    <details v-if="saved">
      <summary>Имя файла и SHA-256</summary>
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
