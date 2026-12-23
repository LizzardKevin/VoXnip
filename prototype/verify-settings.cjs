const assert=require('node:assert/strict')
module.exports=async(page,url)=>{
 const el=s=>page.locator(s), click=s=>el(s).click()
 const tab=n=>click('[data-page="'+n+'"]')
 const state=expr=>page.evaluate(expr)
 const expectVisible=s=>el(s).waitFor({state:'visible'})
 const toSolid=async()=>{await click('[data-row=material] button:last-child');await expectVisible('.window-content.solid')}
 await page.goto(url)
 await toSolid()
 const names=['ChatGPT','Claude','Gemini','WorkBuddy','GitHub','WeChat']
 assert.deepEqual(await el('.themes button').allTextContents(),names)
 assert.equal(await el('.themes button small').count(),0)
 const chooseTheme=name=>el('.themes button').filter({hasText:name}).click()
 assert.deepEqual(await el('.themes button span').allTextContents(),names)
 const search=el('.hub-search input')
 for(const query of ['gemini','Claude','微信']){
  await search.fill(query)
  await expectVisible('.themes')
 }
 await search.fill('')
 assert.equal(await el('.themes button svg').count(),6)
 assert.equal(await el('.themes button svg[viewBox="0 0 24 24"]:has(path)').count(),6)
 const markColors=()=>el('.themes button').evaluateAll(buttons=>buttons.map(b=>{
  const svg=b.querySelector('svg')
  return [b.querySelector('span').textContent,getComputedStyle(svg.querySelector('path'))[b.textContent==='ChatGPT'?'stroke':'fill'],getComputedStyle(svg).color]
 }))
 const dark=await markColors()
 await click('[data-row=theme] button:nth-child(2)')
 await page.mouse.move(0,0)
 await expectVisible('[data-theme=light] .themes')
 // Exercise the actual brand glyph, navigation, and row illustrations.
 for(const name of names){
  await chooseTheme(name)
  const ink=await page.evaluate(()=>{
   const css=q=>getComputedStyle(document.querySelector(q))
   return {
    logo:css('.symbol').color,
    nav:css('.side-rail [data-page="快捷键与系统接管"] svg > :last-child').stroke,
    row:css('[data-row=material] .diagram .lit').stroke,
    theme:css('[data-row=theme] .diagram .lit').fill,
    gradient:css('#icon-split stop:last-child').stopColor,
    text:css('.side-rail [aria-current=page]').color,
    mark:css('.themes button[aria-pressed=true] svg').color
   }
  })
  for(const part of ['logo','nav','row','theme','gradient'])
   assert.equal(ink[part],ink.mark,name+' 的 '+part+' 应跟随浅色图标色，不应混入灰色')
  assert.notEqual(ink.text,ink.logo,'浅色导航文字应单独使用深色以便阅读')
 }
 const luma=rgb=>rgb.reduce((sum,c,i)=>{
  const x=c/255
  return sum+[.2126,.7152,.0722][i]*(x<=.04045?x/12.92:((x+.055)/1.055)**2.4)
 },0)
 for(const [name,fill,signal] of await markColors()){
  const rgb=fill.match(/\d+/g).map(Number)
  const contrast=(luma([224,229,234])+.05)/(luma(rgb)+.05)
  assert.ok(contrast>=3,name+' 浅色图标对比度不足，请调整浅色专用色，勿压灰主题原色')
  const accent=signal.match(/\d+/g).map(Number)
  if(name!=='GitHub')assert.ok(Math.max(...accent)-Math.min(...accent)>120,name+' 浅色图标过灰')
 }
 await click('[data-row=theme] button:last-child')
 await expectVisible('[data-theme=dark] .themes')
 assert.deepEqual(await markColors(),dark)
 assert.equal(await el('[data-row=brand] input').count(),0)
 assert.equal(await el('[data-row=size] button').count(),2)
 assert.equal(await el('.settings-layout').getAttribute('data-size'),'紧凑')
 const select=el('[data-row=language] select')
 assert.equal(await select.inputValue(),'auto')
 assert.equal(await el('[data-row=language] option').count(),7)
 assert.equal(await state('SettingsCenter.localeOf("auto","de-DE")'),'en')
 for(const code of ['fr','ja','es','ko','en','zh']){
  await select.selectOption(code)
  assert.equal(await el('html').getAttribute('lang'),code)
  if(code!=='zh')assert.notEqual(await el('#hub h1').innerText(),'常规与外观')
 }
 await select.selectOption('auto')
 for(const name of names){
  await chooseTheme(name)
  assert.equal(await state('cfg.swatches[0]===cfg.accentC&&frame.style.getPropertyValue("--accent")===cfg.accentC'),true)
 }
 console.log('通过 主题、图标、紧凑布局及语言')
 await tab('快捷键与系统接管')
 assert.equal(await el('[data-row=shortcut2],[data-row=pinKey],[data-row=longKey],[data-row=ocrKey]').count(),0)
 for (let i=0;i<2;i++){
  await click('.extra-key');await expectVisible('[data-hot=add'+i+'].keyActive')
  if(i===0){await page.keyboard.press('Alt+a');assert.match(await el('.hub-alert').textContent(),/已用于/)}
  await page.keyboard.press(i===0?'Alt+s':'Alt+d')
 }
 assert.equal(await el('.extra-key').count(),0)
 assert.deepEqual(await state('cfg.additional'),['Alt + S','Alt + D'])
 assert.equal(await el('.toolkeys .tool-glyph').count(),11)
 await tab('标注与工具栏')
 const point=async s=>{const b=await el(s).boundingBox();return [b.x+b.width/2,b.y+b.height/2]}
 const first=await point('[data-item=move] .handle'),last=await point('[data-item=pen] .handle')
 await page.mouse.move(...first);await page.mouse.down()
 await page.mouse.move(...last,{steps:10});await expectVisible('.insert-at')
 await page.mouse.up()
 assert.equal(await state('cfg.order[4]'),'move')
 assert.equal(await el('.hub-palette button').count(),6)
 assert.equal(await el('.hub-palette input').count(),7)
 await el('.hub-palette button:nth-child(3) input').evaluate(n=>{n.value='#43629f';n.dispatchEvent(new Event('input',{bubbles:true}))})
 assert.equal(await state('cfg.swatches[2]'),'#43629f')
 await click('[data-row=smooth] button:last-child')
 await click('.fontkit .quiet')
 await expectVisible('.fontlist')
 await el('.fontlist input:not([type=file])').fill('Arial')
 if(await el('.fontlist>div button').count())await el('.fontlist>div button').first().click()
 await tab('复制、保存与历史')
 // file:// can show the Windows picker, but has no origin-private filesystem.
 // Serve the exact same bundle from an intercepted loopback origin for this write test.
 const local='http://localhost/Settings.html'
 await page.route(local,route=>route.fulfill({path:require('node:url').fileURLToPath(url),contentType:'text/html; charset=utf-8'}))
 await page.goto(local)
 await toSolid()
 await tab('复制、保存与历史')
 await click('[data-row=folder] [title=编辑路径]')
 await el('.path-editor input').fill('E:\\Shots')
 assert.equal(await state('cfg.folder'),'E:\\Shots')
 // Simulate the system picker; use a real directory in the isolated browser
 // profile for encoding, writing, collision handling and cancellation.
 await page.evaluate(async()=>{
  const root=await navigator.storage.getDirectory()
  const dir=await root.getDirectoryHandle('截图测试',{create:true})
  window.showDirectoryPicker=async opts=>{
   if(opts.mode!=='readwrite')throw Error('需要读写授权')
   if(opts.startIn===dir)throw new DOMException('cancel','AbortError')
   return dir
  }
 })
 await click('[for=choose-output-dir]')
 await page.waitForFunction(()=>cfg.folder==='截图测试')
 await click('.path-editor input')
 assert.equal(await el('.path-editor input').inputValue(),'截图测试')
 await click('.hub-foot .primary')
 await click('[data-act=save]')
 await page.waitForFunction(()=>document.querySelector('#notice').textContent.includes('截图测试/'))
 const firstFile=await page.evaluate(async()=>{
  const folder=SettingsCenter.selectedFolder()
  const name=(await folder.keys().next()).value
  const img=await (await folder.getFileHandle(name)).getFile()
  const data=await createImageBitmap(img)
  return [img.type,data.width,data.height]
 })
 assert.deepEqual(firstFile,await state("['image/png',Math.round(rect.w),Math.round(rect.h)]"))
 await page.evaluate(async()=>{
  const folder=SettingsCenter.selectedFolder()
  const original=(await folder.keys().next()).value
  const file=await (await folder.getFileHandle(original)).getFile()
  const next=await SettingsCenter.saveInFolder(folder,original,file)
  if(next===original||!(await folder.getFileHandle(next)))throw Error('同名截图应保留两份')
 })
 await click('#actions [data-act=settings]')
 await tab('复制、保存与历史')
 assert.equal(await el('.path-editor input').inputValue(),'截图测试')
 await click('.reset-page')
 await click('.hubModal .primary')
 assert.equal(await state('SettingsCenter.selectedFolder()'),null)
 console.log('通过 选择目录、取消保留、实际图片写入与重置')
 await page.goto(url)
 await toSolid()
 await tab('复制、保存与历史')
 assert.equal(await el('[data-row=exclude],[data-row=keepRaw],[data-row=pasteApps]').count(),0)
 await tab('语音与识别')
 assert.equal(await state('cfg.mode'),'点击开始与结束')
 await click('.micbutton');await expectVisible('.micbox[data-phase=recording]')
 await page.waitForFunction(()=>document.querySelector('.meter .lit')!=null)
 await page.waitForTimeout(780);await click('.micbutton');await expectVisible('.micbox[data-phase=playing]');await expectVisible('.micbox[data-phase=idle]')
 const transfer=await page.evaluateHandle(()=>{
  const data=new DataTransfer()
  data.items.add(new File(['# test\n- Rust\n- Rust\n- WebGL'], 'test.md',{type:'text/markdown'}))
  return data
 })
 await el('.dropzone').dispatchEvent('drop',{dataTransfer:transfer})
 await page.waitForFunction(()=>cfg.words.length===2)
 assert.deepEqual(await state('cfg.words'),['Rust','WebGL'])
 console.log('通过 组合键、吸附排序、色板、测试录音回放及拖入词典')
 await click('[data-plugin-link=speech]')
 async function install(){
  await click('[data-plugin=speech] .dl');await click('.hubModal .primary')
  await expectVisible('.progress-line')
  await expectVisible('[data-row=asrLang]')
 }
 await click('[data-plugin=speech] .dl');await click('.hubModal .primary');await click('.hubModal .quiet')
 assert.ok(!(await state('cfg.plugins.speech')))
 await install()
 assert.equal(await el('[data-row=asrLang] select').inputValue(),'自动识别')
 await el('[data-row=asrLang] select').selectOption('日语')
 await click('[data-plugin=speech] [role=switch]')
 assert.equal(await state('cfg.plugins.speech'),'off')
 await click('[data-plugin=speech] .plain-danger');await click('.hubModal .destructive')
 assert.equal(await state('cfg.plugins.speech'),'saved')
 await install()
 assert.equal(await el('[data-row=asrLang] select').inputValue(),'日语')
 await click('[data-plugin=speech] .plain-danger');await click('.delete-data input');await click('.hubModal .destructive')
 assert.equal(await state('cfg.plugins.speech'),'none')
 assert.equal(await state('cfg.asrLang'),'自动识别')
 assert.equal(await el('[data-plugin]').count(),5)
 console.log('通过 插件取消、安装、停用、保留设置及清除数据重装')
 await click('.hub-foot .primary')
 await page.keyboard.press('Alt+a')
 await page.mouse.dblclick(421,334)
 await page.getByText('全屏已复制',{exact:true}).waitFor()
 assert.ok(await state('rect.w===canvas.width&&rect.h===canvas.height'))
 assert.ok(await page.evaluate(async()=> (await navigator.clipboard.read()).some(i=>i.types.includes('image/png'))))
 await click('[data-act=reset]')
 await page.mouse.move(220,130);await page.mouse.down();await page.mouse.move(1180,650,{steps:6});await page.mouse.up()
 for(const tool of ['pen','blur']){
  await click('[data-act='+tool+']')
  for(const hold of [false,true]){
   await page.mouse.move(450,271);await page.mouse.down()
   if(hold)await page.waitForTimeout(1100)
   await page.mouse.move(526,402,{steps:4});await page.mouse.move(585,285,{steps:5});await page.mouse.up()
   assert.equal(await state('!!ops.at(-1).points'),!hold)
   assert.equal(await state('ops.at(-1).id'),tool)
  }
 }
 console.log('通过 全屏复制、长按直线及矩形马赛克')
}
