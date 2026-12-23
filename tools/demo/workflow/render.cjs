// Windows, after node desktop/bundle.cjs. Requires Playwright Chromium,
// an offline Rust toolchain + cache, and FFmpeg + ffprobe on PATH.
// node tools/demo/workflow/render.cjs <empty local work directory>
const assert = require('node:assert/strict')
const fs = require('node:fs')
const path = require('node:path')
const {pathToFileURL} = require('node:url')
const {execFileSync} = require('node:child_process')
const {chromium} = require('../../../prototype/node_modules/playwright-core')

const root = path.resolve(__dirname, '../../..')
const work = path.resolve(process.argv[2])
const viewport = {width:1000, height:600}
const url = file => pathToFileURL(file).href
const fixture = url(path.join(__dirname, 'fixture.html'))
const ffmpeg = (...args) => execFileSync('ffmpeg', ['-v','error','-y',...args], {cwd:work})
const save = (name, value) => fs.writeFileSync(path.join(work,name), JSON.stringify(value))
const center = async loc => {
  const rect = await loc.boundingBox()
  return [Math.round(rect.x+rect.width/2), Math.round(rect.y+rect.height/2)]
}

async function recordSettings(browser) {
  const page = await browser.newPage({offline:true, viewport})
  page.setDefaultTimeout(4000)
  await page.addInitScript(editor => {
    const settings = {language:'en', theme:'dark', material:'solid', brand:'WeChat',
      size:'compact', shortcut:'Alt + A', additional:[], autoUpdate:false, winS:true,
      mouse:[false,false,false], print:true, fullDouble:true, dbl:true, showMeasure:true,
      shade:56, edge:2, editor:{...editor,tourDone:true}}
    window.saved = settings
    window.__TAURI__ = {core:{Channel:class {}, async invoke(cmd,args) {
      switch(cmd) {
        case 'preferences':return {settings,plugins:[], defaultShortcut:settings.shortcut,
          systemLanguage:'en', startup:'off', version:'0.1.0', defaultFolder:'', elevated:false}
        case 'components':return {voice:false,busy:false}
        case 'save_settings':window.saved=args.settings;return
        case 'set_glass':return args.enabled
        case 'startup_state':return 'off'
        default:throw Error(cmd)
      }
    }}}
  },require('../../../desktop/editor.json'))
  const frames = []
  const shot = async (ms, cursor, [x,y]) => {
    const filename = 'react'+frames.length+'.png'
    await page.screenshot({path:path.join(work,'tools',filename)})
    frames.push([filename,ms,cursor,x,y])
  }
  await page.goto(url(path.join(root,'desktop/dist/web/index.html')))
  // Chromium otherwise composites transparent native window corners on white.
  await page.addStyleTag({content:'html { background:#101923 !important }'})
  await page.locator('nav button').nth(3).click()
  const pen = page.locator('[data-item="pen"] select')
  const handle = page.locator('[data-item="pen"] .handle')
  await pen.evaluate(el=>el.closest('.orderstrip').scrollIntoView({block:'center'}))
  await page.waitForTimeout(500)
  const open = await center(pen)
  await page.mouse.move(...open)
  await shot(1000,'arrow',open)
  await pen.click()
  const option = pen.locator('option[value=voice]')
  await option.waitFor()
  await page.waitForTimeout(240)
  await shot(520,'click',open)
  const choice = await center(option)
  choice[0]+=45
  await page.mouse.move(...choice)
  await shot(960,'arrow',choice)
  await option.click()
  await page.waitForFunction(()=>window.saved.editor.toolVariants.pen==='voice')
  const from = await center(handle)
  const to = await center(page.locator('[data-item="move"] .handle'))
  await page.mouse.move(...from)
  await shot(770,'arrow',from)
  await page.mouse.down()
  for(let i=1;i<=17;i++) {
    const t = i/17
    const p = [Math.round(from[0]+(to[0]-from[0])*t),Math.round(from[1]-Math.sin(t*Math.PI)*16+(to[1]-from[1])*t)]
    await page.mouse.move(...p)
    await shot(60,'click',p)
  }
  assert.equal(await page.locator('.held-icon').count(),1)
  assert.equal(await page.evaluate(()=>window.saved.editor.order[0]),'move')
  await shot(400,'click',to)
  await page.mouse.up()
  await page.waitForTimeout(300)
  const saved = await page.evaluate(()=>window.saved)
  assert.equal(saved.editor.order[0],'pen')
  assert.equal(saved.editor.toolVariants.pen,'voice')
  assert.equal(await page.locator('.held-icon,.insert-at').count(),0)
  await page.mouse.move(to[0]+20,to[1]+85)
  await shot(1050,'none',to)
  save('settings.json',saved)
  save('tools/react.json',frames)
  await page.close()
}

async function prepare(browser){
  const page = await browser.newPage({offline:true,viewport})
  await page.goto(fixture+'#chat')
  await page.locator('main').evaluate((el,svg)=>{el.innerHTML=svg},
    fs.readFileSync(path.join(__dirname,'../pelican.svg'),'utf8'))
  for (const name of ['chat','assistant']) {
    if(name==='assistant') await page.evaluate(()=>{
      document.querySelector('header small').textContent='Reference image  /  Pelican Pedal'
      document.querySelector('section').hidden=true
    })
    await page.evaluate(()=>document.fonts.ready)
    await page.screenshot({path:path.join(work,name+'.png')})
    ffmpeg('-i',name+'.png','-pix_fmt','bgra','-f','rawvideo',name+'.bgra')
  }
  await page.close()
  await recordSettings(browser)
}

async function run(){
  for(const dir of ['tools','capture','draft']) fs.mkdirSync(path.join(work,dir),{recursive:true})
  const browser = await chromium.launch()
  try {
    await prepare(browser)
    require('./native.cjs')(root,work)
    await require('./finish.cjs')(browser,work,root,fixture,viewport)
  } finally { await browser.close() }
}
run().catch(error=>{console.error(error);process.exitCode=1})
