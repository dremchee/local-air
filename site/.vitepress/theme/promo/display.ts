// A schematic of the 720 px LCD. Values and curves are examples, never live measurements.
const readings = [
  ['Humidity', '47.0', '%'], ['tVOC', '82', 'ppb'],
  ['Temperature', '22.7', '°C'], ['PM2.5', '9', 'µg/m³'],
]

export function drawDisplay(canvas: HTMLCanvasElement, view: number) {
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
    label('Normal', 530, 141, 42)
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
  label(daily ? '24 h' : '30 d', 580, 143, 49)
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
  label(daily ? '−24 h' : '−30 d', 28, 681, 34)
  label('Now', 608, 681, 34)
}
