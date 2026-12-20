import {
  EdgesGeometry, LineBasicMaterial, LineSegments, MeshBasicMaterial, CanvasTexture, SRGBColorSpace,
  Scene, WebGLRenderer, PerspectiveCamera, Matrix4,
  Mesh, MeshStandardMaterial, Group, Box3, MathUtils, Vector3, Texture, Material, BufferGeometry,
} from 'three'
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js'
import en from '../locales/en/promo'
import { drawDisplay, drawClock, type ClockFace } from './display'

// Local displacement along each shell's front-to-back axis in millimetres,
// then the scroll interval in which the part seats. Reverse for disassembly.
const layers = [
  ['Rear', -47, 0, .56],
  ['Gasket', -23, 0, .40],
  ['Housing', 26, .06, .57],
  ['Carrier', 60, .14, .69],
  ['Seal', 94, .23, .81],
  ['Glass', 130, .30, .94],
] as const

export async function createAssembly(canvas: HTMLCanvasElement, url: string, cable?: Group) {
  const context = canvas.getContext('webgl2', { alpha: true, antialias: true })
  if (!context) throw new Error('WebGL2 unavailable')
  const { scene: model } = await new GLTFLoader().loadAsync(url)
  const renderer = new WebGLRenderer({ canvas, context, alpha: true, antialias: true })
  const scene = new Scene()
  const camera = new PerspectiveCamera(27, 1, .01, 1.5)
  const pivot = new Group()
  pivot.add(model)
  scene.add(pivot)
  // The exported groups have different origins, some down at the foot of the
  // monitor. Centre the scale accent on the part without changing its orientation.
  model.updateMatrixWorld()
  const stack = layers.map(([name, distance, start, end], index) => {
    const part = model.getObjectByName(name)!
    const layer = new Group()
    const origin = new Box3().setFromObject(part, true).getCenter(new Vector3())
    model.worldToLocal(origin)
    layer.position.copy(origin)
    model.add(layer)
    layer.attach(part)
    return { name, layer, origin, distance, start, end, phase: index * 1.38 }
  })
  const resources = new Set<BufferGeometry | Material | Texture>()
  // Draw each face once, then reuse the texture as the visitor scrolls.
  function makeDisplay(face?: ClockFace) {
    const lcd = document.createElement('canvas')
    lcd.width = lcd.height = 720
    // The product render always shows the English device UI.
    if (face) drawClock(lcd, face, en.readings)
    else drawDisplay(lcd, 0, en.readings)
    const texture = new CanvasTexture(lcd)
    texture.flipY = false
    texture.colorSpace = SRGBColorSpace
    texture.anisotropy = Math.min(4, renderer.capabilities.getMaxAnisotropy())
    resources.add(texture)
    return texture
  }
  // Only the product tour uses textures. The setup wizard has a live HTML screen.
  let main: CanvasTexture | undefined
  const clocks = new Map<ClockFace, CanvasTexture>()
  const display = new MeshBasicMaterial({ transparent: true })
  let lcd!: Mesh
  resources.add(display)
  const ink = new LineBasicMaterial({ color: 0xcacaca, transparent: true, depthWrite: false })
  const ground = new MeshBasicMaterial({ color: 0x0d0d0d, polygonOffset: true, polygonOffsetFactor: 1, polygonOffsetUnits: 2 })
  resources.add(ink)
  resources.add(ground)
  model.traverse(node => {
    if (!(node instanceof Mesh)) return
    const material = node.material as MeshStandardMaterial
    const edges = new EdgesGeometry(node.geometry, node.name.startsWith('Unibody') ? 3 : 12)
    const lines = new LineSegments(edges, ink)
    node.add(lines)
    resources.add(edges)
    resources.add(node.geometry)
    resources.add(material)
    node.material = material.emissiveMap && !cable ? display : ground
    if (material.emissiveMap) {
      lcd = node
      resources.add(material.emissiveMap)
    }
  })

  const socket = new Vector3()
  if (cable) {
    // The recess mesh also includes the vent. The contact is centred in USB-C.
    new Box3().setFromObject(model.getObjectByName('Contact')!, true).getCenter(socket)
    model.worldToLocal(socket)
    cable.traverse(part => {
      if (part instanceof Mesh || part instanceof LineSegments) {
        resources.add(part.geometry)
        resources.add(part.material)
      }
    })
    model.add(cable)
  }
  // The LCD is a planar quad in local XY. Map its top-left corner and
  // downward CSS y axis through the same perspective projection as the glass.
  lcd.geometry.computeBoundingBox()
  const { min, max } = lcd.geometry.boundingBox!
  const pixels = new Matrix4().makeScale((max.x - min.x) / 720, (min.y - max.y) / 720, 1)
  pixels.setPosition(min.x, max.y, min.z)
  const viewport = new Matrix4()
  const transform = new Matrix4()
  const eye = new Vector3()
  function placeScreen(screen: HTMLElement) {
    if (lcd.worldToLocal(eye.copy(camera.position)).z <= max.z) {
      screen.style.visibility = 'hidden'
      return
    }
    transform.copy(viewport).multiply(camera.projectionMatrix).multiply(camera.matrixWorldInverse)
      .multiply(lcd.matrixWorld).multiply(pixels)
    // Keep x, y and homogeneous w, flatten depth into the canvas stacking plane.
    const m = transform.elements
    m[2] = m[6] = m[8] = m[9] = m[11] = m[14] = 0
    m[10] = 1
    screen.style.transform = 'matrix3d(' + m.join(',') + ')'
    screen.style.visibility = 'visible'
  }

  // The camera moves from the front glass to the USB socket, all in one coordinate system.
  const poses = [
    [-.93, .16, .329], [-.40, .12, .252], [0, .21, .235],
    [.73, .28, .272], [Math.PI - .37, .22, .283],
  ]
  return {
    // Project from the rendered matrices so markers and the model share a frame.
    anchor(name: string) {
      const mesh = model.getObjectByName(name)
      if (!(mesh instanceof Mesh)) return
      mesh.geometry.computeBoundingBox()
      const center = mesh.geometry.boundingBox.getCenter(new Vector3())
      // The right-hand area of the schematic board stays visible past the seal.
      if (name === 'Backplane') center.x += .018
      const projected = new Vector3()
      return {
        layer: mesh.parent!.name,
        project: () => projected.copy(center).applyMatrix4(mesh.matrixWorld).project(camera),
      }
    },
    resize(minRatio = 1) {
      const { clientWidth: width, clientHeight: height } = canvas
      renderer.setPixelRatio(Math.min(Math.max(window.devicePixelRatio, minRatio), 2))
      renderer.setSize(width, height, false)
      camera.aspect = width / Math.max(1, height)
      camera.updateProjectionMatrix()
      viewport.makeScale(width / 2, -height / 2, 1).setPosition(width / 2, height / 2, 0)
    },
    // A continuous path around the assembled monitor. Pull back as the
    // broader side profile crosses the view between the LCD and the port.
    renderSetup(position: number, gap: number, screen: HTMLElement) {
      const front = Math.min(position, 1)
      const rear = Math.max(position - 1, 0)
      const side = Math.sin(rear * Math.PI)
      if (cable) {
        cable.visible = position === 2 || gap === 0
        cable.position.copy(socket)
        cable.position.z -= gap * .001
      }
      pivot.position.x = .021 * rear * rear
      model.position.set(0, -.042 + .005 * front + .004 * rear, .035)
      pivot.rotation.set(.12 + .09 * front - .09 * rear, -.4 * (1 - front) + (Math.PI - .66) * rear, 0, 'XYZ')
      camera.position.z = (.252 - .032 * front + .047 * rear + .055 * side) * Math.max(1, 1 / camera.aspect)
      renderer.render(scene, camera)
      placeScreen(screen)
    },
    render(progress: number, chapter: number, lensOffset: number, orbit: number, preview: { face: ClockFace, brightness: number }, focus?: ReadonlyMap<string, number>) {
      const turn = MathUtils.smootherstep(progress, .23, .94)
      // A closed curve in scroll space keeps the motion reversible. Begin the
      // drift only after a layer clears its neighbours, and seat it at scale 1.
      // Only the common pivot rotates. Each layer keeps its original axes.
      const angle = orbit * 2 * Math.PI
      // Fan the layers out in height when looking along the stack.
      const depth = Math.cos(poses[0][0] - angle) ** 3
      for (const { name, layer, origin, distance, start, end, phase } of stack) {
        const separation = 1 - MathUtils.smootherstep(progress, start, end)
        const drift = MathUtils.smootherstep(separation, .18, .96)
        const accent = (focus?.get(name) ?? 0) * drift
        const sway = Math.sin(angle + phase)
        const lift = .011 * Math.cos(angle + phase) - .000075 * (distance - 40) * depth
        layer.position.set(
          origin.x + .005 * sway * drift,
          origin.y + lift * drift + .003 * accent,
          origin.z + .001 * distance * separation + .002 * drift * Math.sin(angle - phase),
        )
        layer.scale.setScalar(1 + .085 * accent)
      }
      const customize = chapter >= 1.5 && chapter < 2.5
      if (customize && !clocks.has(preview.face)) clocks.set(preview.face, makeDisplay(preview.face))
      main ??= makeDisplay()
      display.map = customize ? clocks.get(preview.face)! : main
      display.color.setScalar(customize ? preview.brightness / 100 : 1)
      const distance = Math.min(Math.abs(chapter - 1.5), Math.abs(chapter - 2.5))
      display.opacity = (.6 + .4 * turn) * MathUtils.smoothstep(distance, 0, .16)
      model.position.set(0, -.042, -.015 + .05 * turn)
      const step = Math.min(3, Math.floor(chapter))
      const between = MathUtils.smootherstep(chapter, step, step + 1)
      const pose = (axis: number) => MathUtils.lerp(poses[step][axis], poses[step + 1][axis], between)
      const fromStart = (axis: number) => MathUtils.lerp(poses[0][axis], poses[1][axis], turn)
      const view = (axis: number) => chapter <= 1 ? fromStart(axis) : pose(axis)
      const azimuth = view(0) - angle
      // Lift the view along the assembly axis so the plates remain distinct.
      const axial = Math.cos(azimuth) ** 2 * MathUtils.smoothstep(Math.min(orbit, 1 - orbit), 0, .125)
      model.position.y += .036 * axial
      pivot.rotation.set(view(1) + .39 * axial, azimuth, 0, 'XYZ')
      // Smoothly fit either the height or the spread of the parts as the axis turns.
      const wide = view(2) + .227 * axial
      const narrow = view(2) * (2.28 - 1.11 * turn - .85 * axial ** 2) / camera.aspect
      const fit = (wide + narrow + Math.hypot(wide - narrow, .04 * axial)) / (2 * view(2))
      camera.position.z = (view(2) - lensOffset + .036 * Math.sin(turn * Math.PI)) * fit
      renderer.render(scene, camera)
    },
    dispose() {
      for (const resource of resources) {
        if (resource instanceof Texture && resource.image instanceof ImageBitmap) resource.image.close()
        resource.dispose()
      }
      renderer.dispose()
    },
  }
}
