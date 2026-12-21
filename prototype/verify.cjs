// Tests the shipped offline files with the clipboard of headless Chromium.
const { chromium } = require('playwright-core')
const assert = require('node:assert/strict')
const { pathToFileURL } = require('node:url')
const path = require('node:path')
async function run() {
  require('./build.cjs')
  const browser = await chromium.launch({args:['--use-fake-device-for-media-stream','--use-fake-ui-for-media-stream']})
  try {
    const page = await browser.newPage({locale:'zh-CN',offline:true, viewport:{width:1440,height:900}})
    page.setDefaultTimeout(8000)
    await page.context().grantPermissions(['clipboard-write','clipboard-read','microphone','local-fonts'])
    const errors=[]
    page.on('pageerror', e=>errors.push(e.message))
    page.on('console', msg=>{if(msg.type()==='error') errors.push(msg.text())})
    const click=selector=>page.locator(selector).click()
    for(const mode of ['A','B','VoXnip']){
      const combined=mode==='VoXnip'
      const url=pathToFileURL(path.resolve(__dirname,'../artifacts/M1',mode+'.html')).href
      await page.goto(url)
      assert.equal(page.url(),url)
      assert.ok((await page.title()).includes(combined?'截图与标注':mode))
      await page.locator('#bar [data-act=done]').waitFor()
      if(combined){
        await page.locator('#bar canvas.lens').waitFor()
        assert.equal(await page.locator('#rail button').count(),0)
        const image=()=>page.locator('#screen').evaluate(c=>c.toDataURL())
        const before=await image()
        await click('#variants [data-material-choice=solid]')
        assert.equal(await page.locator('canvas.lens').count(),0)
        assert.ok(await image()===before,'切换视觉效果不能改动截图像素')
        await click('#variants [data-material-choice=glass]')
        await page.locator('#properties canvas.lens').waitFor()
      }
      assert.equal(await page.locator('#stage button.tool:not([aria-label])').count(),0,'每个工具都要有名称')
      await page.locator('[data-act=blur]').hover()
      await page.locator('#tip').waitFor()
      assert.match(await page.locator('#tip').textContent(),/马赛克.*M/)
      if(mode!=='B')await click('[data-act=arrowKind]')
      await click('[data-val=double]')
      await click('[data-act=blur]')
      await page.mouse.move(835,392)
      await page.mouse.down()
      await page.mouse.move(1000,520,{steps:5})
      await page.mouse.up()
      await click('[data-act=undo]')
      await click('[data-act=redo]')
      if(combined)await click('#variants [data-material-choice=glass]')
      else await click('#variants button:not(.on)')
      assert.equal(await page.locator('[data-act=blur]').getAttribute('aria-pressed'),'true')
      await click('#actions [data-act=settings]')
      if(combined){
        assert.equal(await page.locator('.tile').count(),0)
        assert.equal(await page.locator('#hub [data-page]').count(),9)
        await page.locator('#hub [data-glass-ready]').waitFor()
        await page.locator('[data-row=boot] .kit-switch canvas').waitFor()
        await click('[data-row=boot] [role=switch]')
        assert.equal(await page.locator('[data-row=boot] [role=switch]').getAttribute('aria-checked'),'true')
        await click('[data-row=material] button:nth-child(3)')
        await page.locator('#hub .solid').waitFor()
        assert.equal(await page.locator('#hub canvas').count(),0)
        assert.equal(await page.locator('[data-row=boot] [role=switch]').getAttribute('aria-checked'),'true')
        await page.getByLabel('搜索设置').fill('穿透')
        await click('[data-row=passthrough] button')
        await click('[data-page=截图与贴图]')
        assert.equal(await page.locator('[data-row=passthrough] button').getAttribute('aria-checked'),'true')
        await click('[data-row=showMeasure] [role=switch]')
        await click('[data-page="复制、保存与历史"]')
        await click('[data-row=format] button:nth-child(2)')
        assert.match(await page.locator('[data-row=name]').textContent(),/\.jpg/)
        await click('[data-row=format] button:first-child')
        await click('[data-page=快捷键与系统接管]')
      }else{
        await click('[data-page=快捷键与系统接管]')
      }
      assert.equal(await page.locator('[data-hot=shortcut]').textContent(),'Alt+A')
      await click('[data-hot=shortcut]')
      await page.keyboard.press('Control+s')
      assert.match(await page.locator('.hub-alert').textContent(),/已用于/)
      await page.keyboard.press('Alt+x')
      assert.match(await page.locator('[data-hot=shortcut]').textContent(),/Alt.*X/)
      await click('.hub-foot .primary')
      if(combined)assert.ok(await page.locator('#measure').isHidden())
      await page.mouse.dblclick(565,394)
      await page.getByText('截图已复制',{exact:true}).waitFor()
      const png=await page.evaluate(async()=> (await navigator.clipboard.read()).some(i=>i.types.includes('image/png')))
      assert.ok(png,'双击后剪贴板应收到 PNG')
      const [file]=await Promise.all([page.waitForEvent('download'),click('[data-act=save]')])
      assert.match(file.suggestedFilename(),/\.png$/)
      assert.equal(await file.failure(),null)
      for(const [width,height] of [[1366,768],[390,844]]){
        await page.setViewportSize({width,height})
        await page.reload()
        await page.locator('#bar').waitFor()
        if(combined){
          await click('#actions [data-act=settings]')
          await page.locator('.hub-scroll').waitFor()
          assert.ok(await page.locator('.hub-scroll').evaluate(s=>s.scrollWidth<=s.clientWidth))
          await click('.hub-foot .primary')
        }
        for(const selector of ['#bar','#rail','#properties','#actions','#variants']){
          const r=await page.locator(selector).boundingBox()
          if(r)assert.ok(r.x>=0&&r.y>=0&&r.x+r.width<=width+1&&r.y+r.height<=height+1,mode+selector+' 超出视口')
        }
      }
      await page.setViewportSize({width:1440,height:900})
      console.log('通过',mode)
    }
    const settingsURL=pathToFileURL(path.resolve(__dirname,'../artifacts/M1/Settings.html')).href
    await page.goto(settingsURL)
    await page.locator('[data-glass-ready]').waitFor()
    assert.equal(await page.title(),'截语 · 设置中心')
    await click('[data-row=material] button:nth-child(2)')
    for(const w of [1440,390]){
      await page.setViewportSize({width:w,height:860})
      for(const name of await page.locator('#hub [data-page]').allTextContents()){
        await click('[data-page="'+name+'"]')
        assert.equal(await page.locator('#hub h1').textContent(),name)
        assert.ok(await page.locator('.hub-row').count()>0)
        assert.ok(await page.locator('.hub-scroll').evaluate(s=>s.scrollWidth<=s.clientWidth),name+' 内容溢出')
      }
    }
    await page.setViewportSize({width:1440,height:900})
    await require('./verify-settings.cjs')(page,settingsURL)
    await page.addInitScript(()=>{
      for(const cls of [HTMLCanvasElement,OffscreenCanvas]){
        const context=cls.prototype.getContext
        cls.prototype.getContext=function(type,...args){
          return type==='webgl2'?null:context.call(this,type,...args)
        }
      }
    })
    await page.reload()
    await page.locator('#hub .solid').waitFor()
    await click('[data-row=boot] [role=switch]')
    assert.equal(await page.locator('[data-row=boot] [role=switch]').getAttribute('aria-checked'),'true')
    await click('.hub-foot .primary')
    await page.locator('body[data-material=solid] #bar').waitFor()
    await click('[data-act=arrowKind]')
    await click('[data-val=open]')
    assert.equal(await page.locator('canvas.lens').count(),0)
    console.log('通过 无图形加速时的纯色界面')
    assert.deepEqual(errors,[])
  }finally{await browser.close()}
}
run().catch(e=>{console.error(e);process.exitCode=1})
