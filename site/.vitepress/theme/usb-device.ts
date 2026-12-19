import type { AdbTransport } from './adb'
import { sha } from './usb-install.ts'

type Alternate = {
  interfaceClass: number
  interfaceSubclass: number
  interfaceProtocol: number
  endpoints: { type: string; direction: string; endpointNumber: number }[]
}
export type Device = AdbTransport & {
  serialNumber?: string
  open(): Promise<void>
  close(): Promise<void>
  configuration: { interfaces: { interfaceNumber: number; alternate: Alternate }[] } | null
  claimInterface(n: number): Promise<void>
  releaseInterface(n: number): Promise<void>
}
const filter = { vendorId: 0x2207, productId: 0x0006, classCode: 0xff, subclassCode: 0x42, protocolCode: 1 }
export type USB = { requestDevice(options: { filters: (typeof filter)[] }): Promise<Device> }
function adb(a: Alternate) {
  return a.interfaceClass === filter.classCode && a.interfaceSubclass === filter.subclassCode &&
    a.interfaceProtocol === filter.protocolCode &&
    ['in', 'out'].every(dir => a.endpoints.some(ep => ep.type === 'bulk' && ep.direction === dir))
}

export async function choose(usb: USB) {
  try {
    return await usb.requestDevice({ filters: [filter] })
  } catch (error) {
    if (error instanceof DOMException && error.name === 'NotFoundError') throw new Error('cancelled')
    throw error
  }
}

export async function withDevice(device: Device, run: (input: number, output: number) => Promise<void>) {
  let opened = false
  try {
    await device.open()
    opened = true
    const channel = device.configuration?.interfaces.find(port => adb(port.alternate))
    if (!channel) throw new Error('missing')
    await device.claimInterface(channel.interfaceNumber)
    try {
      const ep = (dir: string) => channel.alternate.endpoints.find(e => e.type === 'bulk' && e.direction === dir)!.endpointNumber
      await run(ep('in'), ep('out'))
    } finally {
      await device.releaseInterface(channel.interfaceNumber).catch(() => {})
    }
  } catch (error) {
    // Chrome also reports NotFoundError on a transfer after the device vanishes.
    if (error instanceof DOMException && error.name === 'NotFoundError') throw new Error('USB_LOST')
    throw error
  } finally {
    if (opened) await device.close().catch(() => {})
  }
}

export function deviceId(device: Device) {
  const serial = device.serialNumber
  if (!serial || serial === 'unknown' || !/^[A-Za-z0-9_.-]{4,128}$/.test(serial) || /^0+$/.test(serial))
    throw new Error('SERIAL')
  return sha(new TextEncoder().encode(serial))
}

export function saveStartup(id: string, data: Uint8Array) {
  const name = `cgs1-start-${id}.sh`
  const url = URL.createObjectURL(new Blob([new Uint8Array(data)], { type: 'application/octet-stream' }))
  const a = document.createElement('a')
  a.href = url
  a.download = name
  document.body.append(a)
  a.click()
  a.remove()
  setTimeout(() => URL.revokeObjectURL(url), 60000)
  return name
}
