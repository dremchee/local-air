import {
  EdgesGeometry, LineBasicMaterial, LineSegments, MeshBasicMaterial,
  Scene, WebGLRenderer, PerspectiveCamera, Matrix4,
  Mesh, MeshStandardMaterial, Group, Box3, Vector3, Texture, Material, BufferGeometry,
} from 'three'
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js'

export async function createAssembly(canvas: HTMLCanvasElement, url: string, cable: Group) {
  const context = canvas.getContext('webgl2', { alpha: true, antialias: true })
  if (!context) throw new Error('WebGL2 unavailable')
  const { scene: model } = await new GLTFLoader().loadAsync(url)
  const renderer = new WebGLRenderer({ canvas, context, alpha: true, antialias: true })
  const scene = new Scene()
  const camera = new PerspectiveCamera(27, 1, .01, 1.5)
  const pivot = new Group()
  pivot.add(model)
  scene.add(pivot)
  const resources = new Set<BufferGeometry | Material | Texture>()
  let lcd!: Mesh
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
    node.material = ground
    if (material.emissiveMap) {
      lcd = node
      resources.add(material.emissiveMap)
    }
  })

  // The recess mesh also includes the vent. The contact is centred in USB-C.
  model.updateMatrixWorld()
  const socket = new Box3().setFromObject(model.getObjectByName('Contact')!, true).getCenter(new Vector3())
  model.worldToLocal(socket)
  const projected = new Vector3()
  cable.traverse(part => {
    if (part instanceof Mesh || part instanceof LineSegments) {
      resources.add(part.geometry)
      resources.add(part.material)
    }
  })
  model.add(cable)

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

  return {
    projectSocket() {
      return projected.copy(socket).applyMatrix4(model.matrixWorld).project(camera)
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
      cable.visible = position === 2 || gap === 0
      cable.position.copy(socket)
      cable.position.z -= gap * .001
      pivot.position.x = .021 * rear * rear
      model.position.set(0, -.042 + .005 * front + .004 * rear, .035)
      pivot.rotation.set(.12 + .09 * front - .09 * rear, -.4 * (1 - front) + (Math.PI - .66) * rear, 0, 'XYZ')
      camera.position.z = (.252 - .032 * front + .047 * rear + .055 * side) * Math.max(1, 1 / camera.aspect)
      renderer.render(scene, camera)
      placeScreen(screen)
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
