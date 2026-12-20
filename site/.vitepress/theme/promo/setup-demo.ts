import type { Stage } from '../usb-install'

// Preview the same progress labels as the installer without a transport or package.
export function* preview(step: 'start' | 'ready' | 'armed' | 'trial' | 'update'):
  Generator<[Stage, number, number?]> {
  yield ['checking', 500]
  if (step === 'ready') {
    yield ['download', 480]
    for (let percent = 0; percent <= 100; percent += 5) yield ['upload', 70, percent]
    yield ['publish', 420]
    yield ['restart', 500]
  }
}
