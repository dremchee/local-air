// Only clean local Cargo debug profiles after the full check has passed.
import { execFileSync } from 'node:child_process'
import { existsSync, readdirSync, realpathSync } from 'node:fs'
import { join } from 'node:path'

const root = realpathSync(new URL('../', import.meta.url))
const projects = ['panel', 'station', 'tools', 'sdk', 'panel/tools/desktop',
  ...readdirSync(join(root, 'crates')).map(name => join('crates', name))]
const profiles = []
let totalKiB = 0
for (const project of projects) {
  const cwd = join(root, project)
  const manifest = join(cwd, 'Cargo.toml')
  const target = join(cwd, 'target')
  const debug = join(target, 'debug')
  if (!existsSync(manifest) || !existsSync(debug) || realpathSync(debug) !== debug) continue
  const size = execFileSync('du', ['-sk', debug], { encoding: 'utf8' })
  totalKiB += Number.parseInt(size, 10)
  profiles.push({ manifest, target })
}

if (totalKiB > 10 * 1024 * 1024) {
  console.log(`Cargo debug profiles occupy ${(totalKiB / 1024 ** 2).toFixed(1)} GiB. Cleaning local debug builds.`)
  for (const { manifest, target } of profiles) {
    // A user may redirect Cargo to a shared cache outside the checkout.
    const args = ['--offline', '--locked', '--manifest-path', manifest]
    const metadata = execFileSync('cargo', ['metadata', ...args, '--format-version', '1', '--no-deps'], { cwd: root })
    const { target_directory, build_directory } = JSON.parse(metadata)
    if (target_directory !== target || build_directory !== target) continue
    execFileSync('cargo', ['clean', ...args, '--profile', 'dev'], { cwd: root, stdio: 'inherit' })
  }
}
