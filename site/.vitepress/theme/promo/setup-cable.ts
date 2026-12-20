import {
  BackSide, CubicBezierCurve3, EdgesGeometry, ExtrudeGeometry, Group, LineBasicMaterial,
  LineSegments, Mesh, MeshBasicMaterial, Shape, TubeGeometry, Vector3,
} from 'three'

// Millimetres, with the shoulder at z=0. Only the metal tip enters the socket.
export function createCable() {
  const plug = new Group()
  plug.scale.setScalar(.001)
  const outline = new LineBasicMaterial({ color: 0xeeeeee })
  const shell = new MeshBasicMaterial({ color: 0x191919, polygonOffset: true, polygonOffsetFactor: 1, polygonOffsetUnits: 1 })
  const edge = new MeshBasicMaterial({ color: 0xe6e6e6, side: BackSide })
  const metal = new MeshBasicMaterial({ color: 0xbebebe })
  function sleeve(width: number, height: number, z: number, depth: number, material = shell) {
    const r = height / 2
    const x = width / 2 - r
    const section = new Shape()
    section.absarc(x, 0, r, -Math.PI / 2, Math.PI / 2, false)
    section.absarc(-x, 0, r, Math.PI / 2, 1.5 * Math.PI, false)
    section.closePath()
    const geometry = new ExtrudeGeometry(section, { depth, bevelEnabled: false, curveSegments: 16 })
    const mesh = new Mesh(geometry, material)
    mesh.add(new LineSegments(new EdgesGeometry(geometry, 12), outline))
    mesh.position.z = z
    plug.add(mesh)
    const rim = new Mesh(geometry, edge)
    rim.scale.set(1 + .48 / width, 1 + .48 / height, 1 + .24 / depth)
    rim.position.z = z - .12
    plug.add(rim)
  }
  sleeve(8.25, 2.4, 0, 6.5, metal)
  sleeve(11.6, 6.2, -15, 15)
  sleeve(11.7, 6.3, -.55, .4, metal)
  sleeve(5.2, 4.8, -20, 5)
  // The slightly wider, inside-out tube outlines the curved lead in silhouette.
  const path = new CubicBezierCurve3(
    new Vector3(0, 0, -20), new Vector3(0, 0, -39),
    new Vector3(20, -10, -48), new Vector3(52, -8, -60),
  )
  plug.add(new Mesh(new TubeGeometry(path, 40, 1.7, 16), shell))
  plug.add(new Mesh(new TubeGeometry(path, 40, 1.98, 16), edge))
  return plug
}
