<script setup lang="ts">
import { errorMessage, useUsbCopy, type BackupMessage } from './usb-copy'
import { computed, onMounted, shallowRef } from 'vue'
import { readStartup } from './adb'
import { choose, withDevice, deviceId, saveStartup, type USB } from './usb-device'
import { sha } from './usb-install'

const usb = shallowRef<USB>()
const busy = shallowRef<'backup' | 'probe'>()
const messages = useUsbCopy()
const copy = computed(() => ({
  ...messages.value.backup,
  ...messages.value.errors,
  unavailable: messages.value.unavailable,
}))
const result = shallowRef<BackupMessage>()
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

async function connect(action: 'backup' | 'probe') {
  if (!usb.value || busy.value) return
  busy.value = action
  saved.value = undefined
  result.value = 'select'
  try {
    const device = await choose(usb.value)
    await withDevice(device, async (input, output) => {
      if (action === 'probe') {
        result.value = 'connected'
        return
      }
      const id = await deviceId(device)
      result.value = 'reading'
      const data = await readStartup(device, input, output, false, async bytes => known.has(await sha(bytes)))
      saved.value = { name: saveStartup(id, data), hash: await sha(data) }
      result.value = 'saved'
    })
  } catch (error) {
    result.value = errorMessage(error)
  } finally {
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
.usb-probe { margin: 20px 0; padding: 20px; border: 1px solid var(--vp-c-divider); border-radius: 4px; }
.usb-probe p { margin: 8px 0 14px; color: var(--vp-c-text-2); }
.usb-probe p:last-child { margin-bottom: 0; }
.actions { display: flex; flex-wrap: wrap; gap: 10px; }
button { background: var(--vp-button-brand-bg); color: var(--vp-button-brand-text); border-radius: 4px; padding: 10px 18px; font-weight: 600; }
button:hover { background: var(--vp-button-brand-hover-bg); }
.secondary { background: var(--vp-c-default-soft); color: var(--vp-c-text-1); }
.secondary:hover { background: var(--vp-c-default-3); }
button:disabled { opacity: .55; cursor: default; }
summary { cursor: pointer; }
code { display: block; overflow-wrap: anywhere; margin-top: 8px; }
</style>
