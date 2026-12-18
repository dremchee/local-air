import type { hardwareFacts } from './facts'
import type { createAssembly } from './assembly'

type Scene = Awaited<ReturnType<typeof createAssembly>>

export function createCallouts(stage: HTMLElement, canvas: HTMLCanvasElement, scene: Scene, facts: ReturnType<typeof hardwareFacts>) {
  const labels = stage.querySelectorAll<HTMLElement>('.hardware-note')
  const notes = facts.map((fact, i) => {
    const el = labels[i]
    return {
      fact, el, anchor: scene.anchor(fact.part), amount: 0,
      path: el.querySelector('path')!,
      mark: el.querySelector('g')!,
      text: el.querySelector('p')!,
    }
  })
  const focus = new Map<string, number>()
  let width = 0, height = 0, cw = 0, ch = 0, cy = 0
  const ease = (v: number) => {
    const n = Math.max(0, Math.min(1, v))
    return n * n * (3 - 2 * n)
  }
  return {
    measure() {
      const bounds = stage.getBoundingClientRect()
      const box = canvas.getBoundingClientRect()
      width = bounds.width
      height = bounds.height
      cw = box.width
      ch = box.height
      cy = box.top - bounds.top + ch / 2
    },
    // Compute the emphasis before rendering, then project the same frame's
    // transformed anchors. Both the leader and its layer use the same envelope.
    update(offset: number) {
      const mobile = width <= 760
      focus.clear()
      for (const note of notes) {
        const { fact, anchor } = note
        const [start, end] = mobile ? fact.mobile : fact.range
        note.amount = Math.min(offset - start, end - offset) / (mobile ? .16 : .27)
        if (anchor && note.amount > 0) focus.set(anchor.layer, ease(note.amount))
      }
      return focus
    },
    paint() {
      const mobile = width <= 760
      for (const { fact, el, anchor, amount, path, mark, text } of notes) {
        if (!anchor || amount <= 0) {
          if (!el.hidden) el.hidden = true
          continue
        }
        if (el.hidden) el.hidden = false
        const reveal = ease(amount)
        const caption = ease((amount - .25) / .75)
        const point = anchor.project()
        const x = (width + point.x * cw) / 2
        const y = cy - point.y * ch / 2
        const left = fact.side === 'left'
        const edge = width * (left ? .04 : .96)
        const lineY = height * (mobile ? .5 : fact.level)
        const bend = mobile ? width * .5 : width * (left ? .218 : .782)
        const diagonal = Math.min(Math.abs(y - lineY), Math.abs(x - bend))
        const elbow = mobile ? bend : x + (left ? -diagonal : diagonal)
        mark.setAttribute('transform', 'translate(' + x + ' ' + y + ')')
        path.setAttribute('d', 'M' + x + ' ' + y + 'L' + elbow + ' ' + lineY + 'H' + edge)
        path.style.strokeDashoffset = String(1 - reveal)
        el.style.opacity = String(ease(amount * 3))
        text.style.opacity = String(caption)
        text.style.transform = 'translate3d(' + ((1 - caption) * (left ? 14 : -14)) + 'px,' + lineY + 'px,0)'
      }
    },
  }
}
