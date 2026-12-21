const fs=require('node:fs'),path=require('node:path'),icons=require('lucide')
process.chdir(__dirname)
const read=f=>fs.readFileSync(f,'utf8')
const names=`MousePointer2 Move RectangleHorizontal Square Circle Triangle ArrowUpRight ArrowRight MoveUpRight
Pencil Highlighter Type CircleDashed CircleDot CircleCheck CircleHelp Eraser Undo2 Redo2 Pin Mic MicOff
Download Check X Settings2 Settings SlidersHorizontal ScanLine ImagePlus Image Crop RotateCcw Clipboard Copy
ChevronDown ChevronUp ChevronRight ChevronLeft Ellipsis Plus Minus Pipette Volume2 Sun Moon Keyboard Palette
Save Trash2 Monitor Cog PanelLeft LayoutGrid Maximize2 Minimize2 Sparkles Play Pause SquareDashedMousePointer
Clock History Replace RefreshCw Crosshair Layers FileImage ArrowUpDown Mouse ScrollText Eye EyeOff
CirclePlus CircleMinus CornerDownLeft SquareMousePointer ListRestart Menu PinOff Combine ScanText CheckCheck
SquareRoundCorner PanelTop Dot Info PaintBucket ZoomIn SquareCheckBig GripVertical Paintbrush SquarePen
CaseSensitive Bold Italic CaseUpper Speech MessageSquareText Waves ArrowLeftRight FolderOpen Grid2X2
TextCursorInput Hash SquareStack ListFilter Expand Shapes ArrowLeft Milestone CloudOff Ribbon
Search Bell Power MonitorCog PanelBottom LockKeyhole Focus ToggleRight Share2 PanelRight CirclePlay
Puzzle QrCode Globe Cloud Volume1 Timer Database ShieldCheck MousePointerClick ListChecks HardDrive
ChevronsUpDown ScanEye FileDown Package Folder Settings2 Grip ArrowUp ArrowDown MonitorSmartphone
AudioLines WandSparkles KeyRound Plug Zap Compass MoveDiagonal2 Undo Redo Video VideoOff
Languages Captions Clock3 Send SlidersVertical PencilRuler RotateCw Calendar ArrowUpFromLine Camera
Minimize MoonStar BookOpen CircleArrowUp FileText LayoutPanelLeft FileJson Link2`.trim().split(/\s+/)
const pack=Object.fromEntries(names.map(n=>{if(!icons[n]) throw Error(n);return [n,icons[n]]}))
const doc=read('shell.html').replace('<!--brand-->',()=>require('../brand/logo.cjs')).replace('/*styles*/',()=>read('design.css'))
 .replace('/*scripts*/',()=>['const icons='+JSON.stringify(pack),...['ui.js','canvas.js','preferences.js','app.js'].map(read)].join(';\n'))
 .replace('__IMAGE__',()=>fs.readFileSync('alps.png').toString('base64'))
 .replace('<!--license-->',()=>'<!--\n'+read('node_modules/lucide/LICENSE')+'\n-->')
const out=path.resolve('../artifacts/M1')
fs.mkdirSync(out,{recursive:true})

const css=require('node:child_process').execFileSync(process.execPath,[
 'node_modules/@tailwindcss/cli/dist/index.mjs','-i','kit.css','--minify'
],{encoding:'utf8'})
const panel=require('esbuild').buildSync({
 entryPoints:['settings.jsx'],bundle:true,write:false,loader:{".svg":"text"},format:'iife',globalName:'SettingsCenter',
 platform:'browser',jsx:'automatic',minify:true,legalComments:'inline',target:'es2022',
 define:{'process.env.NODE_ENV':'"production"'}
}).outputFiles[0].text
const notices=['vendor/liquid-glass','vendor/marks',...['react','react-dom','scheduler','tailwindcss','@ui-sdk/core','@ui-sdk/react'].map(p=>'node_modules/'+p)]
 .map(dir=>dir+'\n'+read(dir+'/LICENSE')).join('\n')
require('node:child_process').execFileSync('python',['-X','utf8','../agents/package.py'])
const packFiles=['VoXnip-Project-Skills','read-motion-photo'].map(n=>fs.readFileSync('../artifacts/'+n+'.zip').toString('base64'))
const prepared=doc
 .replace('id="prefs" class="surface"','id="hub"')
 .replace('</style>',()=>[read('material.css'),css,read('settings.css'),'</style>'].join('\n'))
 .replace('/*material-layer*/',()=>panel+'\nconst skillPacks='+JSON.stringify(packFiles)+';\n'+read('material.js'))
 .replace('</body>',()=>'<!--'+notices.replaceAll('--','- -')+'-->\n</body>')
for(const mode of ['A','B'])fs.writeFileSync(path.join(out,mode+'.html'),prepared.replace(read('material.css'),'').replaceAll('__MODE__',mode))
const combined=prepared.replaceAll('__MODE__','C')
fs.writeFileSync(path.join(out,'VoXnip.html'),combined)
fs.writeFileSync(path.join(out,'Plugins.html'),combined.replace('<body data-mode=', '<body data-start-settings data-plugins data-mode='))
fs.writeFileSync(path.join(out,'Settings.html'),combined.replace('<body data-mode=', '<body data-start-settings data-mode='))
