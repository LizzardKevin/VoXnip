// Source art for the native toolbar. Red and green are coverage channels,
// replaced by foreground and theme ink at paint time, including in light mode.
const fs = require('node:fs')
const path = require('node:path')
const main = '#ff0000'
const tone = '#00ff00'
const textBadge = `<path stroke="${tone}" d="M14 14h9m-4.5 0v8M14 14v1.5M23 14v1.5"/>`
const micBadge = `<g stroke="${tone}" stroke-width="1.55"><rect x="17" y="11" width="3.6" height="7" rx="1.8"/><path d="M14.5 16a4.3 4.3 0 0 0 8.6 0m-4.3 4.4v2.3"/></g>`
const ring = `<path d="M11.4 17.5c-5.7.7-9.7-1.3-9.5-5.8.1-4.8 4.9-9.3 10.4-9.6 5.3-.3 8.2 2.6 7.5 6.4M5.3 14.3c-.3 2.9.6 5.4 3.6 6.8"/>`
const badge = `<path d="M11.1 17.6a7.7 7.7 0 1 1 6.5-8.8M8 8l2-1.6v7.3M8 13.7h4"/>`
const custom = {
  Circle1: '<circle cx="12" cy="12" r="9.3"/><path stroke="#00ff00" d="M10 9L12.5 7.4V16M10 16H15"/>',
  CircleText: ring + textBadge,
  CircleVoice: ring + micBadge,
  CountText: badge + textBadge,
  CountVoice: badge + micBadge,
  Polyline: '<path d="M3 19L8 9l6.5 6L21 4"/><path stroke="#00ff00" d="m14 5 7-1 1 7"/>',
  Mask: '<path fill="#ff0000" stroke="none" d="M3 3h6v6H3zm12 0h6v6h-6zM9 9h6v6H9zM3 15h6v6H3zm12 0h6v6h-6z"/><path fill="#00ff00" stroke="none" d="M9 3h6v6H9zm6 6h6v6h-6zM3 9h6v6H3zm6 6h6v6H9z"/>',
  SolidArrow: '<path d="M2 12h16"/><path fill="#00ff00" stroke="none" d="m22.5 12-10-6 2.3 6-2.3 6z"/>',
  DoubleArrow: '<path d="M3 12h18"/><path stroke="#00ff00" d="M7 7l-5 5 5 5M17 7l5 5-5 5"/>',
  DashedArrow: '<path d="M2 12h2m3 0h3m3 0h7"/><path stroke="#00ff00" d="m16 6 6 6-6 6"/>',
  Line: '<path d="M2 12h20"/>',
  Dashes: '<path d="M2 12h4m4 0h4m4 0h4"/>',
  Hollow: '<rect x="4" y="4" width="16" height="16" rx="1.5"/>',
  Filled: '<rect x="4" y="4" width="16" height="16" rx="2" stroke="none" fill="#ff0000"/>',
}
const stock = [
  'MousePointer2',
  'Square',
  'Circle',
  'ArrowUpRight',
  'Pencil',
  'Highlighter',
  'Type',
  'Eraser',
  'Undo2',
  'Redo2',
  'Pin',
  'Download',
  'X',
  'Check',
  'GripVertical',
  'Pipette',
  'Play',
  'Clapperboard',
  'Puzzle',
  'ScanText',
  'Table2',
  'Palette',
  'QrCode',
  'GalleryVerticalEnd',
  'Mic',
  'FileAudio',
  'ClipboardList',
  'Copy',
  'Trash2',
  'SquareRoundCorner',
  'ArrowRight',
  'Droplet',
  'Bold',
  'TypeOutline',
  'PaintBucket',
  'CaseSensitive',
  'Minus',
  'Plus',
  'SquarePen',
  'SpellCheck',
  'Scaling',
  'Sparkles',
  'Languages',
]
function artwork(parts, native = true) {
  return parts
    .map(([tag, attrs], i) => {
      const color = i && i === parts.length - 1 ? tone : main
      const props = Object.entries(attrs)
        .map(([key, v]) => key + '="' + v + '"')
        .join(' ')
      const ink = native ? ` stroke="${color}"` : ''
      return `<${tag}${ink} ${props}/>`
    })
    .join('')
}
module.exports = (out, lucide) => {
  const symbols = Object.fromEntries(stock.map((name) => [name, artwork(lucide[name])]))
  Object.assign(symbols, custom)
  const ids = Object.keys(symbols)
  const group = ids.map((id, i) => `<g transform="translate(${i * 24} 0)">${symbols[id]}</g>`).join('')
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${ids.length * 24}" height="24" fill="none" stroke="${main}" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">${group}</svg>`
  fs.writeFileSync(path.join(out, 'tools.svg'), svg)
  fs.writeFileSync(path.join(out, 'tools.txt'), ids.join('\n'))
  // The editor and the settings page use the same geometry. Resolve the
  // native coverage channels to live CSS colors in the WebView.
  return function settingsIcon(name) {
    if (custom[name]) {
      const paths = custom[name].replaceAll(main, 'currentColor').replaceAll(tone, 'var(--icon-accent)')
      return `<g>${paths}</g>`
    }
    if (!lucide[name]) throw new Error('找不到图标 ' + name)
    return artwork(lucide[name], false)
  }
}
