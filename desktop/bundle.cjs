// The approved M1 components share the pinned frontend toolchain and theme data.
const fs = require('node:fs'),
  path = require('node:path')
const { createRequire } = require('node:module')
const { execFileSync } = require('node:child_process')
const ui = path.resolve(__dirname, '../prototype'),
  out = path.join(__dirname, 'dist'),
  web = path.join(out, 'web')
const requireUI = createRequire(path.join(ui, 'package.json'))
const read = (p) => fs.readFileSync(path.join(ui, p), 'utf8')
const css = execFileSync(
  process.execPath,
  ['node_modules/@tailwindcss/cli/dist/index.mjs', '-i', 'kit.css', '--minify'],
  { cwd: ui, encoding: 'utf8' }
)
fs.mkdirSync(web, { recursive: true })
const logo = fs.readFileSync(path.join(__dirname, 'wordmark.svg'), 'utf8').trim()
const lucide = requireUI('lucide')
const settingsIcon = require('./glyphs.cjs')(out, lucide)
require('./native-labels.cjs')(out)
const names =
  'SlidersHorizontal ScanLine Keyboard X Minus Power Settings ChevronDown Palette Mouse Monitor Sun Moon RotateCcw Plus SquarePen Languages Square Info Check PanelBottom CaseSensitive Camera MousePointerClick Expand ScanText SquareMousePointer Crosshair Layers ArrowRight CheckCheck CircleHelp'.split(
    ' '
  )
names.push('Play', 'Sparkles', 'ShieldUser', 'ShieldCheck', 'MousePointer2', 'Circle')
names.push('History', 'Trash2', 'Images')
names.push('Puzzle', 'Download', 'Minimize2', 'RefreshCw', 'Search')
names.push('Polyline', 'CircleText', 'CircleVoice', 'CountText')
names.push('QrCode', 'GalleryVerticalEnd', 'Clapperboard', 'AudioLines', 'Mic', 'BookOpen', 'FileDown', 'CountVoice', 'Volume2')
names.push(
  ...'Copy Save FolderOpen PencilRuler Eye EyeOff GripVertical Pencil Highlighter ArrowUpRight Type Circle1 Mask Eraser SquareRoundCorner PaintBucket Waves Hash Pin ZoomIn Bold ClipboardPaste'.split(
    ' '
  )
)
const icons = Object.fromEntries(names.map((name) => [name, settingsIcon(name)]))
requireUI('esbuild').buildSync({
  entryPoints: [path.join(__dirname, 'interface.jsx')],
  outfile: path.join(web, 'interface.js'),
  bundle: true,
  write: true,
  loader: { '.svg': 'text' },
  format: 'iife',
  jsx: 'automatic',
  target: 'es2022',
  minify: true,
  nodePaths: [path.join(ui, 'node_modules')],
  define: { 'process.env.NODE_ENV': '"production"', ICONS: JSON.stringify(icons) },
})
const notices = [
  'vendor/liquid-glass',
  ...['react', 'react-dom', 'scheduler', 'tailwindcss', '@ui-sdk/core', '@ui-sdk/react', 'lucide'].map(
    (p) => 'node_modules/' + p
  ),
]
  .map((dir) => dir + '\n' + read(dir + '/LICENSE'))
  .join('\n')
fs.writeFileSync(path.join(out, 'UI-LICENSES.txt'), notices)
fs.writeFileSync(
  path.join(web, 'interface.css'),
  [
    read('design.css'),
    css,
    read('settings.css'),
    fs.readFileSync(path.join(__dirname, 'settings/quick-tools.css'), 'utf8'),
    fs.readFileSync(path.join(__dirname, 'desktop.css'), 'utf8'),
    fs.readFileSync(path.join(__dirname, 'settings/history.css'), 'utf8'),
    fs.readFileSync(path.join(__dirname, 'settings/color-picker.css'), 'utf8'),
  ].join('\n')
)
fs.copyFileSync(path.join(__dirname, 'preview.webp'), path.join(web, 'preview.webp'))
fs.writeFileSync(
  path.join(web, 'index.html'),
  `<!doctype html><html lang="zh-CN">
<head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>VoXnip</title><link rel="stylesheet" href="interface.css"></head>
<body><div id="hub"></div><template id="logo">${logo}</template>
<script src="interface.js"></script></body></html>`
)
