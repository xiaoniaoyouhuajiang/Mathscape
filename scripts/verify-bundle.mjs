#!/usr/bin/env node
// 跨平台校验 Tauri 打包产物中是否真实包含 mathscape CLI sidecar 与 skills/mathscape-worknet 资源。
// 用法：
//   node scripts/verify-bundle.mjs macos <path/to/Mathscape.app>
//   node scripts/verify-bundle.mjs linux <path/to/Mathscape_*.deb>
//   node scripts/verify-bundle.mjs windows <path/to/bundle-or-target-release-dir>

import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync } from 'node:fs'
import { execFileSync } from 'node:child_process'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'

const [platform, rawTarget] = process.argv.slice(2)
if (!platform || !rawTarget) {
  console.error('用法: node scripts/verify-bundle.mjs <macos|linux|windows> <path>')
  process.exit(2)
}

const target = resolve(rawTarget)
const REQUIRED_SKILL_FILES = [
  'skills/mathscape-worknet/SKILL.md',
  'skills/mathscape-worknet/references/runtime-capabilities.md',
  'skills/mathscape-worknet/references/reader-primer.md',
]

function requireFile(path, label, checkExec = false) {
  if (!existsSync(path)) {
    throw new Error(`缺失 ${label}: ${path}`)
  }
  const st = statSync(path)
  if (!st.isFile() || st.size === 0) {
    throw new Error(`无效文件 ${label}: ${path} (size=${st.size})`)
  }
  if (checkExec && process.platform !== 'win32' && (st.mode & 0o111) === 0) {
    throw new Error(`缺少可执行权限 ${label}: ${path}`)
  }
  console.log(`[verify-bundle] OK ${label}: ${path} (${st.size} bytes)`)
}

function verifyMacosApp(appPath) {
  const macosDir = join(appPath, 'Contents', 'MacOS')
  const resDir = join(appPath, 'Contents', 'Resources')
  requireFile(join(macosDir, 'mathscape-desktop'), 'desktop binary', true)
  const cliPath = join(macosDir, 'mathscape')
  requireFile(cliPath, 'bundled mathscape CLI sidecar', true)
  for (const rel of REQUIRED_SKILL_FILES) {
    requireFile(join(resDir, rel), rel)
  }
  // 冒烟执行包内 mathscape --help，确保二进制可在本机独立拉起
  const helpOut = execFileSync(cliPath, ['--help'], { encoding: 'utf8', timeout: 10000 })
  if (!helpOut.includes('mcp')) {
    throw new Error(`包内 mathscape --help 未包含 mcp 子命令:\n${helpOut}`)
  }
  console.log('[verify-bundle] macOS .app 校验全部通过（CLI + Skill + mcp 冒烟）')
}

if (platform === 'macos') {
  if (target.endsWith('.dmg')) {
    requireFile(target, 'macOS dmg installer')
    const mountPoint = mkdtempSync(join(tmpdir(), 'mathscape-verify-dmg-'))
    execFileSync('hdiutil', ['attach', '-nobrowse', '-readonly', '-mountpoint', mountPoint, target], {
      stdio: 'inherit',
    })
    try {
      verifyMacosApp(join(mountPoint, 'Mathscape.app'))
      console.log('[verify-bundle] macOS .dmg 挂载校验全部通过')
    } finally {
      try {
        execFileSync('hdiutil', ['detach', mountPoint, '-force'], { stdio: 'ignore' })
      } catch {}
      rmSync(mountPoint, { recursive: true, force: true })
    }
  } else {
    verifyMacosApp(target)
  }
} else if (platform === 'linux') {
  const listing = execFileSync('dpkg', ['-c', target], { encoding: 'utf8' })
  const lines = listing.split(/\r?\n/)
  const hasDesktop = lines.some((l) => /\/bin\/mathscape-desktop$/.test(l.trim()))
  const hasCli = lines.some((l) => /\/bin\/mathscape$/.test(l.trim()))
  if (!hasDesktop) throw new Error(`.deb 中未找到 mathscape-desktop:\n${target}`)
  if (!hasCli) throw new Error(`.deb 中未找到 bundled mathscape CLI:\n${target}`)
  for (const rel of REQUIRED_SKILL_FILES) {
    if (!lines.some((l) => l.includes(rel))) {
      throw new Error(`.deb 中未找到打包资源 ${rel}`)
    }
  }
  console.log('[verify-bundle] Linux .deb 包结构校验全部通过（CLI + Skill）')
} else if (platform === 'windows') {
  // 在 Windows 构建环境下，同时核验 release 输出目录与 sidecar/resources 准备情况
  const desktopExe = join(target, 'mathscape-desktop.exe')
  const cliExe = join(target, 'mathscape.exe')
  requireFile(desktopExe, 'desktop exe')
  requireFile(cliExe, 'bundled mathscape.exe')
  const helpOut = execFileSync(cliExe, ['--help'], { encoding: 'utf8', timeout: 10000 })
  if (!helpOut.includes('mcp')) {
    throw new Error(`mathscape.exe --help 未包含 mcp 子命令:\n${helpOut}`)
  }
  // 若传入的是安装目录，验证 skills；若传入的是 target/release，验证 nsis 目录已产出安装包
  const installedSkill = join(target, REQUIRED_SKILL_FILES[0])
  if (existsSync(installedSkill)) {
    for (const rel of REQUIRED_SKILL_FILES) {
      requireFile(join(target, rel), rel)
    }
    console.log('[verify-bundle] Windows 安装目录校验全部通过（CLI + Skill + mcp 冒烟）')
  } else {
    const nsisDir = join(target, 'bundle', 'nsis')
    if (!existsSync(nsisDir)) {
      throw new Error(`未找到已安装的 skills 或 NSIS 产物目录: ${nsisDir}`)
    }
    const installers = readdirSync(nsisDir).filter((name) => name.endsWith('-setup.exe'))
    if (installers.length === 0) {
      throw new Error(`NSIS 目录未找到 *-setup.exe: ${nsisDir}`)
    }
    console.log(`[verify-bundle] OK NSIS installer: ${join(nsisDir, installers[0])}`)

    // 递归查找 Tauri 生成的 installer.nsi，确认脚本显式打包了 mathscape.exe 与 SKILL.md
    function findNsi(dir) {
      if (!existsSync(dir)) return null
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const full = join(dir, entry.name)
        if (entry.isFile() && entry.name === 'installer.nsi') return full
        if (entry.isDirectory()) {
          const found = findNsi(full)
          if (found) return found
        }
      }
      return null
    }
    const nsiScript = findNsi(join(target, 'nsis')) || findNsi(nsisDir)
    if (!nsiScript) {
      throw new Error(`未在 ${target} 下找到 installer.nsi，无法确认安装包内容清单`)
    }
    const nsi = readFileSync(nsiScript, 'utf8')
    if (!nsi.includes('mathscape.exe')) {
      throw new Error(`installer.nsi 未打包 mathscape.exe: ${nsiScript}`)
    }
    if (!nsi.includes('SKILL.md')) {
      throw new Error(`installer.nsi 未打包 skills/mathscape-worknet/SKILL.md: ${nsiScript}`)
    }
    console.log(`[verify-bundle] OK installer.nsi (${nsiScript}) 包含 mathscape.exe 与 SKILL.md`)
    console.log('[verify-bundle] Windows 构建产物校验通过')
  }
} else {
  throw new Error(`不支持的平台参数: ${platform}`)
}
