// Settings business logic in Chromium. The Windows checks separately verify
// the compositor, global shortcuts, clipboard contents and actual window bounds.
const assert = require('node:assert/strict')
const path = require('node:path')
const { pathToFileURL } = require('node:url')
const { createRequire } = require('node:module')
const { chromium } = createRequire(path.resolve(__dirname, '../prototype/package.json'))('playwright-core')
const brands = require('../prototype/themes.json')

async function test(){
 const browser = await chromium.launch()
 try {
  const page = await browser.newPage({offline:true,viewport:{width:1060,height:736}})
  const errors = []
  page.on('pageerror',error=>errors.push(error.message))
  page.setDefaultTimeout(4000)
  await page.addInitScript(()=>{
   const settings = {brand:'WeChat',theme:'dark',language:'auto',size:'compact',material:'solid',
    print:true,winS:true,shortcut:'Alt + A',additional:[],mouse:[false,false,false],
    fullDouble:true,dbl:true,showMeasure:true,edge:2,shade:56}
   window.calls=[]
   window.saved=settings
   window.__TAURI__={core:{Channel:class {},async invoke(command,args){
     switch(command){
      case 'preferences':return {settings,defaultShortcut:settings.shortcut,systemLanguage:'en',startup:'off'}
      case 'set_glass':return args.enabled
      case 'startup_state':return 'off'
      case 'set_startup':return args.enable?'on':'off'
      case 'record_shortcut':window.recording=args.channel;return
      case 'save_settings':
       if(window.rejectChange){window.rejectChange=false;throw Error('保存失败')}
       window.saved=args.settings;return
      case 'settings_window':window.calls.push(args.op);return
      default:throw Error(command)
     }
   }}}
  })
  await page.goto(pathToFileURL(path.join(__dirname,'dist','index.html')).href)
  const click=selector=>page.locator(selector).first().click()
  const nav=i=>page.locator('nav button').nth(i).click()
  const lang=code=>page.locator('select').selectOption(code)
  const saved=()=>page.evaluate(()=>window.saved)
  await page.locator('nav').waitFor()
  assert.match(await page.title(),/^VoXnip/)
  const logo = page.locator('.hub-name svg')
  assert.equal(await logo.getAttribute('aria-label'),'VoXnip')
  assert.equal(await logo.locator('title').textContent(),'VoXnip')
  assert.equal(await logo.evaluate(el=>el.getBBox().x+el.getBBox().width <= el.viewBox.baseVal.width && el.viewBox.baseVal.width === 486),true,'设置左上角只显示图标和 VoXnip')
  assert.equal(await page.locator('html').getAttribute('lang'),'en')
  assert.equal(await page.locator('.window-shell').evaluate(el=>getComputedStyle(el).borderRadius),'27px')
  assert.equal(await page.locator('select option').count(),7)
  assert.equal(await page.locator('.themes button').count(),6)
  const themeRows=await page.locator('.themes button').evaluateAll(list=>new Set(list.map(el=>el.offsetTop)).size)
  assert.equal(themeRows,1,'默认窗口的六个主题应在一排')
  for(const name of Object.keys(brands)){
   await page.getByRole('button',{name,exact:true}).click()
   assert.equal((await saved()).brand,name)
  }
  await page.getByRole('button',{name:'Light',exact:true}).click()
  for(const code of ['zh','en','ja','ko','es','fr']){
   await lang(code)
   await page.waitForFunction(c=>document.documentElement.lang===c,code)
   for(const [width,height,roomy] of [[1060,736,false],[820,570,false],[660,480,false],[660,480,true]]){
    await page.setViewportSize({width,height})
    await page.locator('.segment').last().locator('button').nth(Number(roomy)).click()
    for(const tab of [0,1,2]){
     await nav(tab)
     const overflow=await page.evaluate(()=>[...document.querySelectorAll('.hub-scroll,.settings-layout,.side-rail,.hub-content,.hub-foot')].filter(x=>x.scrollWidth>x.clientWidth+1).map(x=>x.className))
     assert.deepEqual(overflow,[],`${code} ${width} 第 ${tab+1} 页出现横向溢出`)
    }
    await nav(0)
   }
  }
  console.log('通过六种显示语言、六套主题、紧凑与宽松布局、三档窗口宽度和大圆角')
  await page.setViewportSize({width:1060,height:736})
  await lang('zh')
  await nav(1)
  await click('.captureKey')
  await page.keyboard.press('Control+Shift+k')
  assert.equal((await saved()).shortcut,'Ctrl + Shift + K')
  await click('.extra .quiet')
  await page.evaluate(()=>window.recording.onmessage('Alt + A'))
  await page.waitForFunction(()=>window.saved.additional.length===1)
  await click('.extra .quiet')
  await page.evaluate(()=>window.recording.onmessage('Alt + A'))
  assert.equal((await saved()).additional.length,1)
  await page.keyboard.press('F8')
  assert.deepEqual((await saved()).additional,['Alt + A','F8'])
  assert.equal(await page.locator('.extra .quiet').count(),0)
  await click('.row-control > button.inline-action')
  assert.equal((await saved()).shortcut,'Alt + A')
  assert.deepEqual((await saved()).additional,['Ctrl + Shift + K','F8'])
  await click('.extra .inline-action')
  assert.deepEqual((await saved()).additional,['F8'])
  await click('.captureKey')
  await page.keyboard.press('Escape')
  assert.equal((await saved()).shortcut,'Alt + A')
  await click('[role=switch]')
  assert.equal((await saved()).print,false)
  await page.evaluate(()=>{window.rejectChange=true})
  await click('[role=switch]')
  await page.locator('.save-status.error').waitFor()
  assert.equal(await page.locator('[role=switch]').first().getAttribute('aria-checked'),'false')
  await nav(2)
  await page.locator('[role=switch]').last().click()
  assert.equal((await saved()).fullDouble,false)
  await click('.hub-foot .primary')
  assert.equal(await page.evaluate(()=>window.calls.at(-1)),'capture')
  assert.deepEqual(errors,[])
  console.log('通过快捷键录入、去重、上限、取消、失败回退及截图入口')
 } finally { await browser.close() }
}
test().catch(error=>{console.error(error);process.exitCode=1})
