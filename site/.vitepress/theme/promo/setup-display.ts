// Schematic 720 × 720 factory screens, in the same language as the stock UI.
// The highlight marks the next touch on the physical monitor.
export function drawSetup(lcd: HTMLCanvasElement, action: number, progress: number) {
  const ctx = lcd.getContext('2d')!
  const dark = '#0d0d0d', white = '#ececec', muted = '#aaa'
  ctx.lineCap = ctx.lineJoin = 'round'
  ctx.textBaseline = 'middle'
  function box(x: number, y: number, w: number, h: number, r: number, color: string) {
    ctx.fillStyle = color
    ctx.beginPath()
    ctx.roundRect(x, y, w, h, r)
    ctx.fill()
  }
  function text(value: string, x: number, y: number, size: number, color = muted, align: CanvasTextAlign = 'left') {
    ctx.fillStyle = color
    ctx.font = '400 ' + size + 'px Arial, sans-serif'
    ctx.textAlign = align
    ctx.fillText(value, x, y)
  }
  function path(d: string, color = muted, width = 8) {
    ctx.strokeStyle = color
    ctx.lineWidth = width
    ctx.stroke(new Path2D(d))
  }
  function ring(x: number, y: number, r: number, color: string, width: number) {
    ctx.strokeStyle = color
    ctx.lineWidth = width
    ctx.beginPath()
    ctx.arc(x, y, r, 0, Math.PI * 2)
    ctx.stroke()
  }
  function touch(x: number, y: number, radius: number) {
    ctx.globalAlpha = 1 - progress
    ring(x, y, radius + 48 * progress, white, 6)
    ctx.globalAlpha = 1
  }
  box(0, 0, 720, 720, 0, dark)
  ctx.strokeStyle = '#888'
  ctx.lineWidth = 4
  ctx.strokeRect(2, 2, 716, 716)
  if (action === 0) {
    text('10:24', 36, 52, 36)
    path('M588 35h77v32h-77z M676 46v10', muted, 4)
    box(595, 42, 48, 18, 1, muted)
    // Quick settings: Wi-Fi, display brightness, settings.
    for (const x of [140, 360, 580]) box(x - 90, 266, 180, 180, 90, x === 580 ? white : '#252525')
    path('M84 336 Q140 288 196 336 M102 357 Q140 325 178 357 M120 378 Q140 361 160 378')
    box(133, 391, 14, 14, 7, muted)
    ring(360, 356, 31, muted, 8)
    ctx.save()
    ctx.translate(360, 356)
    for (let i = 0; i < 8; i++) {
      path('M0 49v10')
      ctx.rotate(Math.PI / 4)
    }
    ctx.restore()
    ctx.save()
    ctx.translate(580, 356)
    ring(0, 0, 37, dark, 27)
    for (let i = 0; i < 8; i++) {
      box(-10, -60, 20, 22, 4, dark)
      ctx.rotate(Math.PI / 4)
    }
    ctx.restore()
    touch(580, 356, 94)
    return
  }
  path('M77 46L48 75L77 104', white)
  text(['', 'Settings', 'About', 'Developer Options'][action], 360, 78, 50, white, 'center')
  if (action === 1) {
    const menu = ['Date & Time', 'Location', 'PM2.5 Sensor', 'Language', 'Reset', 'About', 'Private Cloud']
    menu.forEach((value, i) => {
      const x = 17 + 352 * (i % 2), y = 193 + 123 * Math.floor(i / 2)
      const active = value === 'About'
      box(x, y, 334, 105, 18, active ? white : '#252525')
      text(value, x + 167, y + 55, 40, active ? dark : muted, 'center')
    })
    touch(643, 491, 32)
  } else if (action === 2) {
    box(27, 159, 666, 119, 18, white)
    text('Name', 52, 221, 39, dark)
    text('Qingping Air Monitor', 196, 221, 39, dark)
    text('Model', 52, 346, 40)
    text('CGS1', 286, 346, 40)
    path('M52 401H668 M52 511H668', '#454545', 3)
    text('Firmware', 52, 456, 40)
    text('4.1.8_0287', 286, 456, 40)
    text('×7', 360, 610, 100, white, 'center')
    touch(481, 222, 58)
  } else {
    const options = ['Enable Debug Mode', 'Adbd Debugging', 'Serial Port Debugging']
    options.forEach((value, i) => {
      const y = 235 + 125 * i
      const active = i === 1
      if (active) box(24, y - 58, 672, 116, 18, white)
      text(value, 49, y + 3, 42, active ? dark : muted)
      box(553, y - 33, 118, 66, 33, active ? dark : '#444')
      const shift = active ? Math.min(1, progress * 2) : 0
      box(561 + 52 * shift, y - 25, 50, 50, 25, active ? white : muted)
    })
    touch(638, 360, 38)
  }
}
