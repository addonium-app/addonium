#!/usr/bin/env node
// Generates every Addonium brand asset from one source of truth (BRAND below).
//
//   npm run brand                 # default atomic number
//   npm run brand -- --number 137 # try another number
//
// Text is converted to outlines with the committed Space Grotesk fonts, so the
// SVGs render identically everywhere and need no installed fonts.
// Outputs: assets/brand/*.svg, assets/brand/app-icon-1024.png, the app icon set
// in src-tauri/icons/ (via `tauri icon`), the sidebar mark in ui/src/lib/brand/ and the
// docs logo/favicon in docs/assets/brand/.

import { spawnSync } from 'node:child_process'
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { Resvg } from '@resvg/resvg-js'
import opentype from 'opentype.js'

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..', '..')
const OUT = join(ROOT, 'assets', 'brand')
const UI_OUT = join(ROOT, 'ui', 'src', 'lib', 'brand')
const ICONS = join(ROOT, 'src-tauri', 'icons')

const numberArg = process.argv.indexOf('--number')
const BRAND = {
  symbol: 'An',
  // Atomic number: 119 is the first element past the real periodic table (ends at 118).
  number: numberArg > 0 ? process.argv[numberArg + 1] : '119',
  name: 'ADDONIUM',
  wordmark: 'Addonium',
  colors: {
    tile: '#5A48E0', // violet
    number: '#F5A524', // amber
    ink: '#17162B',
    paper: '#F7F6FB',
    white: '#FFFFFF',
  },
}

function loadFont(file) {
  const buf = readFileSync(join(OUT, 'fonts', file))
  return opentype.parse(buf.buffer.slice(buf.byteOffset, buf.byteOffset + buf.byteLength))
}
const bold = loadFont('SpaceGrotesk-Bold.ttf')
const medium = loadFont('SpaceGrotesk-Medium.ttf')

/** Outline `text` as SVG path data. `anchor: 'middle'` centres it on x. */
function outline(font, text, { size, x, y, anchor = 'start', tracking = 0 }) {
  const opts = { kerning: true, letterSpacing: tracking }
  const width = font.getAdvanceWidth(text, size, opts)
  const x0 = anchor === 'middle' ? x - width / 2 : x
  return { d: font.getPath(text, x0, y, size, opts).toPathData(2), width }
}

const capHeight = (font) => font.tables.os2.sCapHeight / font.unitsPerEm

// The tile lives in a 100×100 box: rounded square 8..92, like the design canvas.
function tileContent(variant) {
  const c = BRAND.colors
  const parts = []
  if (variant === 'icon') {
    // App icon: symbol only, larger and optically centred. The number and name are
    // illegible at Dock sizes (maintainer feedback), so they're left out.
    const size = 44
    const s = outline(bold, BRAND.symbol, { size, x: 50, y: 50 + (capHeight(bold) * size) / 2, anchor: 'middle' })
    return `<path fill="${c.white}" d="${s.d}"/>`
  }
  if (variant !== 'symbol') {
    const n = outline(medium, BRAND.number, { size: 11, x: 17, y: 25 })
    parts.push(`<path fill="${c.number}" d="${n.d}"/>`)
  }
  if (variant === 'full') {
    const s = outline(bold, BRAND.symbol, { size: 42, x: 50, y: 65, anchor: 'middle' })
    const nm = outline(medium, BRAND.name, { size: 7.5, x: 50, y: 83, anchor: 'middle', tracking: 0.08 })
    parts.push(`<path fill="${c.white}" d="${s.d}"/>`)
    parts.push(`<path fill="${c.white}" fill-opacity="0.72" d="${nm.d}"/>`)
  } else {
    const size = variant === 'compact' ? 44 : 46
    const s = outline(bold, BRAND.symbol, { size, x: 50, y: 68, anchor: 'middle' })
    parts.push(`<path fill="${c.white}" d="${s.d}"/>`)
  }
  return parts.join('')
}

function markSvg(variant, title) {
  return (
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" role="img" aria-label="${title}">` +
    `<rect x="8" y="8" width="84" height="84" rx="16" fill="${BRAND.colors.tile}"/>` +
    tileContent(variant) +
    `</svg>\n`
  )
}

function lockupSvg(theme) {
  const c = BRAND.colors
  const textColor = theme === 'dark' ? c.paper : c.ink
  const size = 73 // wordmark size relative to a 100-unit mark
  const gap = 27
  const baseline = 50 + (capHeight(bold) * size) / 2
  const word = outline(bold, BRAND.wordmark, { size, x: 100 + gap, y: baseline, tracking: -0.01 })
  // Transparent background: "dark" means light text for use on dark surfaces.
  const width = Math.ceil(100 + gap + word.width + 16)
  return (
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${width} 100" role="img" aria-label="Addonium">` +
    `<rect x="8" y="8" width="84" height="84" rx="16" fill="${c.tile}"/>` +
    tileContent('symbol') +
    `<path fill="${textColor}" d="${word.d}"/>` +
    `</svg>\n`
  )
}

// macOS app icon on Apple's 1024 grid: an 824×824 body inset 100 px, with a soft shadow.
function appIconSvg() {
  const body = 824
  const inset = 100
  const s = body / 84 // tile (84 units wide) → body
  const t = inset - 8 * s
  return (
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024">` +
    `<defs><filter id="shadow" x="-10%" y="-10%" width="120%" height="125%">` +
    `<feDropShadow dx="0" dy="12" stdDeviation="14" flood-color="${BRAND.colors.ink}" flood-opacity="0.3"/>` +
    `</filter></defs>` +
    `<rect x="${inset}" y="${inset}" width="${body}" height="${body}" rx="185" fill="${BRAND.colors.tile}" filter="url(#shadow)"/>` +
    `<g transform="translate(${t.toFixed(3)} ${t.toFixed(3)}) scale(${s.toFixed(5)})">${tileContent('icon')}</g>` +
    `</svg>\n`
  )
}

// The .dmg window's background (#165), 660×400 points: drag the app (left) onto Applications
// (right). Positions must match bundle.macOS.dmg in src-tauri/tauri.conf.json, where icon
// positions are their centres. The faint tiles echo the element tile.
const DMG = { width: 660, height: 400, app: [170, 190], applications: [490, 190] }
function dmgBackgroundSvg() {
  const c = BRAND.colors
  const { width, height, app, applications } = DMG
  const tiles = []
  for (let y = -14; y < height; y += 46) {
    for (let x = -10; x < width; x += 46) {
      tiles.push(`<rect x="${x}" y="${y}" width="40" height="40" rx="7"/>`)
    }
  }
  const y = app[1]
  const from = app[0] + 82
  const to = applications[0] - 82
  const mid = (from + to) / 2
  const label = outline(medium, 'Drag Addonium to Applications', {
    size: 17,
    x: width / 2,
    y: 338,
    anchor: 'middle',
  })
  return (
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${width} ${height}">` +
    `<defs>` +
    // Tiles fade out towards the middle, so the icons sit on calm paper.
    `<radialGradient id="fade" cx="50%" cy="48%" r="62%">` +
    `<stop offset="0.35" stop-color="#000"/><stop offset="1" stop-color="#fff"/>` +
    `</radialGradient>` +
    `<mask id="edges"><rect width="${width}" height="${height}" fill="url(#fade)"/></mask>` +
    `<radialGradient id="glow" cx="50%" cy="47%" r="50%">` +
    `<stop offset="0" stop-color="${c.tile}" stop-opacity="0.07"/>` +
    `<stop offset="1" stop-color="${c.tile}" stop-opacity="0"/>` +
    `</radialGradient></defs>` +
    `<rect width="${width}" height="${height}" fill="${c.paper}"/>` +
    `<g fill="${c.ink}" fill-opacity="0.03" mask="url(#edges)">${tiles.join('')}</g>` +
    `<rect width="${width}" height="${height}" fill="url(#glow)"/>` +
    `<path d="M${from} ${y} Q${mid} ${y - 34} ${to} ${y}" fill="none" stroke="${c.tile}" stroke-width="6" stroke-linecap="round"/>` +
    `<path d="M${to - 17} ${y - 15} L${to} ${y} L${to - 21} ${y + 6}" fill="none" stroke="${c.tile}" stroke-width="6" stroke-linecap="round" stroke-linejoin="round"/>` +
    `<path fill="${c.ink}" fill-opacity="0.62" d="${label.d}"/>` +
    `</svg>\n`
  )
}

function write(path, content) {
  mkdirSync(dirname(path), { recursive: true })
  writeFileSync(path, content)
  console.log(`wrote ${path.replace(ROOT + '/', '')}`)
}

write(join(OUT, 'mark.svg'), markSvg('full', `Addonium mark: An, element ${BRAND.number}`))
write(join(OUT, 'mark-compact.svg'), markSvg('compact', 'Addonium mark'))
write(join(OUT, 'mark-symbol.svg'), markSvg('symbol', 'Addonium'))
write(join(OUT, 'lockup-light.svg'), lockupSvg('light'))
write(join(OUT, 'lockup-dark.svg'), lockupSvg('dark'))
const iconSvg = appIconSvg()
write(join(OUT, 'app-icon.svg'), iconSvg)
const png = new Resvg(iconSvg, { fitTo: { mode: 'width', value: 1024 } }).render().asPng()
write(join(OUT, 'app-icon-1024.png'), png)
write(join(UI_OUT, 'mark-symbol.svg'), markSvg('symbol', 'Addonium'))
// The full wordmark, for the welcome screen (light and dark themes).
write(join(UI_OUT, 'lockup-light.svg'), lockupSvg('light'))
write(join(UI_OUT, 'lockup-dark.svg'), lockupSvg('dark'))
write(join(ROOT, 'docs', 'assets', 'brand', 'mark-symbol.svg'), markSvg('symbol', 'Addonium'))
// The docs header's lockup and heading font, matching addonium.app (#231).
write(join(ROOT, 'docs', 'assets', 'brand', 'lockup-dark.svg'), lockupSvg('dark'))
for (const file of ['SpaceGrotesk-Bold.ttf', 'OFL.txt']) {
  const dest = join(ROOT, 'docs', 'assets', 'brand', 'fonts', file)
  mkdirSync(dirname(dest), { recursive: true })
  copyFileSync(join(OUT, 'fonts', file), dest)
  console.log(`wrote ${dest.replace(ROOT + '/', '')}`)
}

// The .dmg background at 1× and 2×, combined into one TIFF that Finder shows sharply on Retina
// screens (macOS's tiffutil; elsewhere the PNGs are written and the TIFF is left as it is).
const dmgSvg = dmgBackgroundSvg()
const DMG_OUT = join(ROOT, 'src-tauri', 'dmg')
const dmg1x = new Resvg(dmgSvg, { fitTo: { mode: 'width', value: DMG.width } }).render().asPng()
const dmg2x = new Resvg(dmgSvg, { fitTo: { mode: 'width', value: DMG.width * 2 } }).render().asPng()
write(join(OUT, 'dmg-background.svg'), dmgSvg)
write(join(OUT, 'dmg-background.png'), dmg1x)
write(join(OUT, 'dmg-background@2x.png'), dmg2x)
if (process.platform === 'darwin') {
  mkdirSync(DMG_OUT, { recursive: true })
  const r = spawnSync(
    'tiffutil',
    ['-cathidpicheck', join(OUT, 'dmg-background.png'), join(OUT, 'dmg-background@2x.png'), '-out', join(DMG_OUT, 'background.tiff')],
    { stdio: 'inherit' },
  )
  if (r.status !== 0) throw new Error('tiffutil failed')
  console.log('wrote src-tauri/dmg/background.tiff')
} else {
  console.log('skipped src-tauri/dmg/background.tiff (needs macOS tiffutil)')
}

// Regenerate the app icons with the Tauri CLI, keeping exactly the files the repo already
// tracks (desktop set only; tauri also emits Android/iOS folders we don't ship).
const tmp = mkdtempSync(join(tmpdir(), 'addonium-icons-'))
try {
  const r = spawnSync('npx', ['tauri', 'icon', join(OUT, 'app-icon-1024.png'), '-o', tmp], {
    cwd: ROOT,
    stdio: 'inherit',
  })
  if (r.status !== 0) throw new Error('tauri icon failed')
  for (const file of readdirSync(ICONS)) {
    const src = join(tmp, file)
    if (existsSync(src)) {
      copyFileSync(src, join(ICONS, file))
      console.log(`updated src-tauri/icons/${file}`)
    }
  }
} finally {
  rmSync(tmp, { recursive: true, force: true })
}
console.log(`\nBrand assets built for "${BRAND.symbol}", element ${BRAND.number}.`)
