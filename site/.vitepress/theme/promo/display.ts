// A schematic of the 720 px LCD. Values and curves are examples, never live measurements.
import type en from '../locales/en/promo'

export function drawDisplay(canvas: HTMLCanvasElement, view: number, labels: typeof en.readings) {
  const readings = [
    [labels.humidity, labels.humidityValue, '%'], ['tVOC', '82', 'ppb'],
    [labels.temperature, labels.temperatureValue, '°C'], ['PM2.5', '9', labels.pmUnit],
  ]
  const ctx = canvas.getContext('2d')!
  const ink = '#dedede'
  const guide = '#9c9c9c'
  ctx.fillStyle = '#0d0d0d'
  ctx.fillRect(0, 0, 720, 720)
  ctx.lineWidth = 3
  ctx.lineJoin = 'round'
  ctx.lineCap = 'round'
  function line(x: number, y: number, x2: number, y2: number, color = ink) {
    ctx.strokeStyle = color
    ctx.beginPath()
    ctx.moveTo(x, y)
    ctx.lineTo(x2, y2)
    ctx.stroke()
  }
  function label(text: string, x: number, y: number, size: number, outline = false) {
    ctx.font = '400 ' + size + 'px Arial, sans-serif'
    ctx.fillStyle = ink
    ctx.strokeStyle = ink
    if (outline) ctx.strokeText(text, x, y)
    else ctx.fillText(text, x, y)
  }
  ctx.strokeStyle = guide
  ctx.strokeRect(2, 2, 716, 716)
  label('10:24', 31, 55, 34)
  for (let i = 0; i < 4; i++) line(527 + i * 11, 52, 527 + i * 11, 45 - 8 * i)
  ctx.strokeRect(602, 25, 69, 28)
  ctx.strokeRect(610, 32, 43, 14)
  line(677, 33, 677, 45)
  line(30, 80, 690, 80, guide)
  label('CO₂', 30, 143, 45)
  if (!view) {
    label('628', 22, 340, 237, true)
    label('ppm', 444, 336, 49)
    label(labels.normal, 530, 141, 42)
    line(30, 386, 690, 386)
    line(359, 413, 359, 688, guide)
    line(30, 550, 690, 550, guide)
    readings.forEach(([name, value, unit], i) => {
      const x = i % 2 ? 388 : 30
      const y = i < 2 ? 450 : 604
      label(name, x, y, 39)
      label(value, x, y + 76, 71)
      label(unit, x + ctx.measureText(value).width + 16, y + 76, 33)
    })
    return
  }
  const daily = view === 1
  const period = daily ? labels.day : labels.month
  label(period, 580, 143, 49)
  label(daily ? '628' : '608–1144', 25, 285, 135, true)
  label('ppm', daily ? 274 : 606, 284, 39)
  const y = (value: number) => 610 - (value - 500) * .42
  ctx.setLineDash([6, 12])
  for (const value of [600, 800, 1000]) line(34, y(value), 686, y(value), guide)
  ctx.setLineDash([])
  if (daily) {
    const samples = [756,785,902,927,990,1021,1075,1100,932,715,650,720,788,945,980,899,832,876,905,985,1040,932,698,628]
    ctx.lineWidth = 6
    for (let i = 1; i < samples.length; i++) {
      const step = 650 / (samples.length - 1)
      line(35 + (i - 1) * step, y(samples[i - 1]), 35 + i * step, y(samples[i]))
    }
    ctx.lineWidth = 3
  } else {
    for (let i = 0; i < 30; i++) {
      const low = 608 + 97 * Math.abs(Math.sin(i * 1.7))
      const high = 890 + 254 * Math.abs(Math.cos(i * .74))
      ctx.strokeRect(34 + 22 * i, y(high), 12, y(low) - y(high))
    }
  }
  line(32, 615, 688, 615)
  for (let i = 0; i <= 24; i++) line(32 + i * 27.3, 615, 32 + i * 27.3, i % 6 ? 625 : 634)
  label('−' + period, 28, 681, 34)
  ctx.textAlign = 'right'
  label(labels.now, 684, 681, 34)
  ctx.textAlign = 'left'
}

export const clockFaces = ['analog', 'flip', 'sensors'] as const
export type ClockFace = typeof clockFaces[number]

// Monochrome counterparts of the three CGS1 screen savers.
export function drawClock(canvas: HTMLCanvasElement, face: ClockFace, labels: typeof en.readings) {
  const ctx = canvas.getContext('2d')!
  const ink = '#dedede'
  const guide = '#999'
  ctx.fillStyle = '#0d0d0d'
  ctx.fillRect(0, 0, 720, 720)
  ctx.strokeStyle = guide
  ctx.lineWidth = 3
  ctx.strokeRect(2, 2, 716, 716)
  ctx.textAlign = 'center'
  ctx.textBaseline = 'middle'
  function text(value: string, x: number, y: number, size: number, color = ink) {
    ctx.fillStyle = color
    ctx.font = '400 ' + size + 'px Arial, sans-serif'
    ctx.fillText(value, x, y)
  }
  function line(x: number, y: number, x2: number, y2: number, width = 3, color = guide) {
    ctx.strokeStyle = color
    ctx.lineWidth = width
    ctx.beginPath()
    ctx.moveTo(x, y)
    ctx.lineTo(x2, y2)
    ctx.stroke()
  }
  function ticks(x: number, y: number, r: number, count: number) {
    for (let i = 0; i < count; i++) {
      const angle = 2 * Math.PI * i / count
      const dx = Math.cos(angle), dy = Math.sin(angle)
      const hour = count === 60 && i % 5 === 0
      const inner = r - (hour ? 28 : 13)
      line(x + inner * dx, y + inner * dy, x + r * dx, y + r * dy, hour ? 9 : 3, hour ? ink : guide)
    }
  }
  if (face === 'analog') {
    ticks(360, 360, 313, 60)
    function gauge(x: number, y: number, name: string, value: string) {
      ticks(x, y, 81, 44)
      text(name, x, y - 22, 30)
      text(value, x, y + 23, 40)
    }
    gauge(360, 196, 'PM2.5', '9')
    gauge(196, 360, 'tVOC', '82')
    gauge(524, 360, 'CO₂', '628')
    gauge(360, 524, labels.temperatureValue + '°', '47%')
    ctx.lineCap = 'round'
    line(360, 360, 224, 238, 13, ink)
    line(360, 360, 522, 583, 9, ink)
    line(330, 383, 589, 194, 4)
    line(360, 360, 361, 360, 30, ink)
    line(360, 360, 361, 360, 13, '#0d0d0d')
    return
  }
  const compact = face === 'sensors'
  const height = compact ? 304 : 394
  for (const [i, value] of ['10', '24'].entries()) {
    const x = 26 + i * 344
    ctx.strokeStyle = guide
    ctx.beginPath()
    ctx.roundRect(x, 360 - height / 2, 324, height, 23)
    ctx.stroke()
    text(value, x + 162, 374, 252)
    line(x + 2, 360, x + 322, 360, 9, '#0d0d0d')
    line(x, 360, x + 324, 360)
  }
  if (compact) {
    text(labels.weekday + ' 16', 359, 115, 58)
    const values = [['PM2.5', '9'], ['tVOC', '82'], ['CO₂', '628'], [labels.shortTemperature, labels.temperatureValue + '°'], ['RH', '47%']]
    values.forEach(([name, value], i) => {
      text(name, 86 + i * 137, 583, 32, guide)
      text(value, 86 + i * 137, 641, 45)
    })
  }
}
