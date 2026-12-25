// The approved M1 components share the pinned frontend toolchain and theme data.
const fs = require('node:fs'),
  path = require('node:path')
const { createRequire } = require('node:module')
const ui = path.resolve(__dirname, '../prototype'),
  out = path.join(__dirname, 'dist'),
  web = path.join(out, 'web')
const requireUI = createRequire(path.join(ui, 'package.json'))
const read = (p) => fs.readFileSync(path.join(ui, p), 'utf8')
const esbuild = requireUI('esbuild')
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
names.push('History', 'Trash2', 'Images','Table2','ArrowUp','ArrowDown','ArrowLeft')
names.push('Puzzle', 'Download', 'Minimize2', 'RefreshCw', 'Search')
names.push('Polyline', 'CircleText', 'CircleVoice', 'CountText')
names.push('QrCode', 'GalleryVerticalEnd', 'Clapperboard', 'AudioLines', 'Mic', 'BookOpen', 'FileDown', 'CountVoice', 'Volume2')
names.push(
  ...'Copy Save FolderOpen PencilRuler Eye EyeOff GripVertical Pencil Highlighter ArrowUpRight Type Circle1 Mask Eraser SquareRoundCorner PaintBucket Waves Hash Pin ZoomIn Bold ClipboardPaste'.split(
    ' '
  )
)
const versions = Object.fromEntries(Object.keys(require('./official-plugins.json')).map(id => [
  id,require('../plugins/'+id+'/plugin.json').version,
]))
const icons = Object.fromEntries(names.map((name) => [name, settingsIcon(name)]))
esbuild.buildSync({
  entryPoints: [path.join(__dirname, 'interface.jsx')],
  outfile: path.join(web, 'interface.js'),
  bundle: true,
  write: true,
  loader: { '.svg': 'text' },
  format: 'iife',
  jsx: 'automatic',
  target: 'es2022',
  charset: 'utf8',
  minify: true,
  nodePaths: [path.join(ui, 'node_modules')],
  define: { 'process.env.NODE_ENV': '"production"', ICONS: JSON.stringify(icons), MARKET_VERSIONS: JSON.stringify(versions) },
})
const notices = [
  'vendor/liquid-glass',
  ...['react', 'react-dom', 'scheduler', 'lucide'].map(
    (p) => 'node_modules/' + p
  ),
]
  .map((dir) => dir + '\n' + read(dir + '/LICENSE'))
  .join('\n')
fs.writeFileSync(path.join(out, 'UI-LICENSES.txt'), notices)
// Share the settings styles, without the frozen prototype's editor or the
// Tailwind utilities for its canvas controls.
const css = [
  'settings/base.css',
  '../prototype/settings.css',
  'settings/quick-tools.css',
  'desktop.css',
  'settings/lenses.css',
  'settings/history.css',
  'settings/color-picker.css',
].map((name) => fs.readFileSync(path.join(__dirname, name), 'utf8')).join('\n')
const styles = esbuild.transformSync(css, { loader: 'css', charset: 'utf8', minify: true })
fs.writeFileSync(path.join(web, 'interface.css'), styles.code)
fs.copyFileSync(path.join(__dirname, 'preview.webp'), path.join(web, 'preview.webp'))
fs.writeFileSync(
  path.join(web, 'index.html'),
  `<!doctype html><html lang="zh-CN">
<head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>VoXnip</title><link rel="stylesheet" href="interface.css"></head>
<body><div id="hub"></div><template id="logo">${logo}</template>
<script src="interface.js"></script></body></html>`
)
