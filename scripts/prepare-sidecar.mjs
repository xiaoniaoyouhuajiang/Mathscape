#!/usr/bin/env node
// 编译 mathscape-cli 并按 Tauri externalBin 命名规范复制到 apps/mathscape-desktop/binaries/mathscape-<triple>[.exe]。
// 用法：node scripts/prepare-sidecar.mjs [--release] [--target <triple>]

import { chmodSync, copyFileSync, existsSync, mkdirSync, statSync } from 'node:fs'
import { execFileSync, spawnSync } from 'node:child_process'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const here = dirname(fileURLToPath(import.meta.url))
const repoRoot = resolve(here, '..')
const args = process.argv.slice(2)
const release = args.includes('--release')

let explicitTarget = process.env.TAURI_ENV_TARGET_TRIPLE || ''
const targetFlagIdx = args.indexOf('--target')
if (targetFlagIdx >= 0 && args[targetFlagIdx + 1]) {
  explicitTarget = args[targetFlagIdx + 1]
}

function detectHostTriple() {
  const out = execFileSync('rustc', ['-vV'], { encoding: 'utf8' })
  const match = out.match(/^host:\s*(\S+)/m)
  if (!match) throw new Error(`无法从 rustc -vV 解析 host triple:\n${out}`)
  return match[1]
}

function cargoTargetDir() {
  const raw = execFileSync('cargo', ['metadata', '--no-deps', '--format-version=1'], {
    cwd: repoRoot,
    encoding: 'utf8',
  })
  const meta = JSON.parse(raw)
  if (!meta.target_directory) throw new Error('cargo metadata 缺少 target_directory')
  return meta.target_directory
}

const hostTriple = detectHostTriple()
const triple = explicitTarget || hostTriple
const isWindows = triple.includes('windows')
const exeSuffix = isWindows ? '.exe' : ''

const cargoArgs = ['build', '-p', 'mathscape-cli', '--locked']
if (release) cargoArgs.push('--release')
if (explicitTarget && explicitTarget !== hostTriple) {
  cargoArgs.push('--target', explicitTarget)
}

console.log(`[prepare-sidecar] cargo ${cargoArgs.join(' ')} (triple=${triple})`)
const res = spawnSync('cargo', cargoArgs, { cwd: repoRoot, stdio: 'inherit' })
if (res.status !== 0) {
  process.exit(res.status ?? 1)
}

const targetRoot = cargoTargetDir()
const profileDir = release ? 'release' : 'debug'
const builtPath =
  explicitTarget && explicitTarget !== hostTriple
    ? join(targetRoot, explicitTarget, profileDir, `mathscape${exeSuffix}`)
    : join(targetRoot, profileDir, `mathscape${exeSuffix}`)

if (!existsSync(builtPath)) {
  throw new Error(`未找到编译产物: ${builtPath}`)
}

const outDir = join(repoRoot, 'apps', 'mathscape-desktop', 'binaries')
mkdirSync(outDir, { recursive: true })
const destPath = join(outDir, `mathscape-${triple}${exeSuffix}`)
copyFileSync(builtPath, destPath)
if (!isWindows) {
  chmodSync(destPath, 0o755)
}

const sizeMiB = (statSync(destPath).size / (1024 * 1024)).toFixed(2)
console.log(`[prepare-sidecar] ready: ${destPath} (${sizeMiB} MiB)`)
