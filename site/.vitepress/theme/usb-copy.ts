import { useCopy } from './locales'
import en from './locales/en/usb'
import ru from './locales/ru/usb'

export type UsbError = keyof typeof en.errors
export type BackupMessage = keyof typeof en.backup | UsbError | 'unavailable'

export function useUsbCopy() {
  return useCopy(en, ru)
}

export function errorMessage(error: unknown): UsbError {
  if (error instanceof DOMException && error.name === 'NotFoundError') return 'cancelled'
  if (error instanceof Error && Object.hasOwn(en.errors, error.message)) return error.message as UsbError
  return 'access'
}
