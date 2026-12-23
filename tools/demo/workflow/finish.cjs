// The cursor and shortcut are editorial guides. The frames underneath are
// untouched captures, not a reconstruction of the product interface.
const fs = require('node:fs')
const path = require('node:path')
const assert = require('node:assert/strict')
const {execFileSync} = require('node:child_process')
const {pathToFileURL} = require('node:url')

// Animate the project artwork only before capture. The last frame uses exactly
// the same source as the frozen image supplied to the real editor.
async function ride(page, shot) {
  const art = fs.readFileSync(path.join(__dirname,'../pelican.svg'),'utf8')
  await page.locator('main').evaluate((el,svg)=>{el.innerHTML=svg},art)
  for(let i=0;i<24;i++){
    await page.evaluate(t=>{
      const svg=document.querySelector('main svg')
      const turn=t*2*Math.PI
      for(const wheel of svg.querySelectorAll('#wheels use')){
        wheel.setAttribute('transform','rotate('+720*t+' '+wheel.getAttribute('x')+' 427)')
      }
      const band=svg.querySelector('#scarf')
      band.setAttribute('transform','rotate('+(5*Math.sin(turn*2))+' 501 162)')
      const road=svg.querySelector('[stroke-dasharray]')
      road.setAttribute('stroke-dashoffset',String(t*191*3))
      const x=33*Math.cos(turn)-27*Math.sin(turn)
      const y=33*Math.sin(turn)+27*Math.cos(turn)
      const crank=svg.querySelector('#crank')
      crank.setAttribute('d','M'+(492-x)+' '+(424-y)+'l'+2*x+' '+2*y+'m-16 0h32M'+(476-x)+' '+(424-y)+'h32')
      const front=svg.querySelector('#front-leg')
      const rear=svg.querySelector('#rear-leg')
      const shin=svg.querySelector('#ankle')
      shin.style.display='none'
      function leg(el,hx,hy,px,py) {
        const kx=(hx+px)/2+55,ky=(hy+py)/2-12
        el.setAttribute('d','M'+hx+' '+hy+' L'+(kx+14)+' '+ky+' L'+(px+9)+' '+(py-20)+
          ' q30 6 36 15l-55 1L'+(kx-15)+' '+(ky+11)+' L'+(hx-26)+' '+hy+'Z')
      }
      leg(rear,507,243,492-x,424-y)
      leg(front,427,251,492+x,424+y)
    },i/24)
    await shot(i===0?420:70)
  }
  await page.locator('main').evaluate((el,svg)=>{el.innerHTML=svg},art)
  await shot(160)
}

module.exports = async (browser, work, root, fixture, viewport, scenes = ['capture','draft','tools']) => {
  const output = path.join(root,'docs/media')
  fs.mkdirSync(output, {recursive:true})
  for(const name of scenes) {
    const dir = path.join(work,name)
    const read = file => JSON.parse(fs.readFileSync(path.join(dir,file)))
    const native = read('native.json')
    const page = await browser.newPage({offline:true,viewport})
    page.setDefaultTimeout(4500)
    const frames = []
    if(name==='tools'){
      const pixels=execFileSync('ffmpeg',['-v','error','-i',path.join(dir,'react2.png'),'-pix_fmt','rgb24','-f','rawvideo','-'],{maxBuffer:2000000})
      for(const pos of [0,999,599000,599999])
        assert.ok(Math.max(...pixels.subarray(pos*3,pos*3+3))<64,'White fringe on window corners')
    }
    const shot = async ms => {
      const id = 'master'+frames.length+'.png'
      await page.screenshot({path:path.join(dir,id),caret:'initial'})
      frames.push([id,ms])
    }
    const agent = name==='draft'
    const settings = name==='tools'
    const start = fixture+(agent?'#assistant':'#chat')
    if(!settings){
      await page.goto(start)
      if(!agent) await ride(page,shot)
      if(!agent) await page.evaluate(()=>{
        const cue=document.createElement('div')
        cue.id='hotkey'
        cue.style.cssText='position:fixed;left:663px;top:503px;display:flex;gap:8px;align-items:center;color:#304349;font:600 22px Segoe UI'
        for(const text of ['Alt','+','A']){
          const key=document.createElement('span')
          key.textContent=text
          if(text!=='+') key.style.cssText='border-radius:10px;padding:5px 14px;background:#25383d;color:#cff88e;box-shadow:0 3px 0 #102429'
          cue.append(key)
        }
        document.body.append(cue)
      })
      if(agent) {
        assert.equal(await page.locator('.model:has(+ em)').innerText().then(s=>s.trim()),'GTP-6.X Cosmos HIGH')
        assert.equal(await page.locator('header b').innerText(),'Pelican Pedal')
        assert.equal(await page.locator('nav strong').innerText(),'ChatGTP')
        assert.equal(await page.locator('.identity').innerText().then(s=>s.slice(-7)),'account')
        assert.ok(await page.locator('header .branch').isVisible())
        assert.ok(await page.locator('.meter').isVisible())
        const account = await page.locator('.identity').boundingBox()
        const lastProject = await page.locator('.placeholder').last().boundingBox()
        assert.ok(lastProject.y+lastProject.height<=account.y,'Leave space above the account row')
        await page.locator('.preview').evaluate(img=>img.decode())
      }
      if(!agent) {
        // The shortcut cue is outside the selected area. No motion can slip
        // between the held illustration and the frame fed to the editor.
        const clip = {x:170,y:56,width:660,height:374}
        const crop = execFileSync('ffmpeg',['-v','error','-i',path.join(work,'chat.png'),
          '-vf','crop=660:374:170:56','-pix_fmt','rgb24','-f','rawvideo','-'])
        const held = execFileSync('ffmpeg',['-v','error','-i','-','-pix_fmt','rgb24','-f','rawvideo','-'],
          {input:await page.screenshot({clip})})
        assert.ok(held.equals(crop),'Freeze the cycling frame before the shortcut cue')
      }
      await shot(agent?1700:750)
    }
    const layer = await browser.newPage({offline:true,viewport})
    await layer.goto(fixture)
    await layer.setContent(`<body style="margin:0">
      <img width="1000" height="600">
      <svg style="position:fixed;filter:drop-shadow(0 1px 1px #15293d)" width="56" height="56">
        <circle id="click" cx="23" cy="23" r="19" stroke="#cdfd8e" stroke-width="2" fill="#b3f07444"/>
        <path id="pointer" d="M23 23L25 46L31 40L36 50L41 47L36 38L45 37Z" fill="#fff" stroke="#162831" stroke-width="1.8" stroke-linejoin="round"/>
        <path id="cross" d="M23 8V38M8 23H38" stroke="white" stroke-width="2"/>
      </svg>`)
    const steps = [...(settings?read('react.json'):[]),...native]
    for (let [file,ms,style,x,y] of steps) {
      if(name==='capture') {
        if(file==='native15.png') ms=480
        if(file==='native24.png') {ms=280;style='click'}
        if(file==='native25.png') ms=380
      }
      await layer.evaluate(async ([file,style,x,y])=>{
        const img=document.querySelector('img')
        img.src=file
        await img.decode()
        const svg=document.querySelector('svg')
        svg.style.left=(x-23)+'px'
        svg.style.top=(y-23)+'px'
        svg.style.display=style==='none'?'none':'block'
        document.querySelector('#pointer').style.display=style==='cross'?'none':'block'
        document.querySelector('#cross').style.display=style==='cross'?'block':'none'
        document.querySelector('#click').style.display=style==='click'?'block':'none'
      },[pathToFileURL(path.join(dir,file)).href,style,x,y])
      const id = 'master'+frames.length+'.png'
      await layer.screenshot({path:path.join(dir,id)})
      frames.push([id,ms])
      if((settings&&file==='react2.png')||(name==='capture'&&style==='none')){
        fs.copyFileSync(path.join(dir,id),path.join(output,name+'.png'))
      }
    }
    await layer.close()
    if(!settings) {
      const draft = page.getByLabel('Original draft')
      const before = await draft.inputValue()
      const original = await draft.elementHandle()
      if(!agent)await page.locator('#hotkey').evaluate(el=>el.remove())
      const files = ['screen.png',...(agent?['clip.mp4','notes.txt']:[])]
      const input = page.locator('[type=file]')
      await input.setInputFiles(files.map(f=>path.join(dir,f)))
      assert.deepEqual(await input.evaluate(n=>Array.from(n.files,f=>[f.name,f.size])),
        files.map(f=>[f,fs.statSync(path.join(dir,f)).size]))
      assert.equal(await page.locator('figure').count(),agent?2:1)
      await page.locator('figure img').evaluate(img=>img.decode())
      assert.equal(await page.locator('figure img').evaluate(img=>img.naturalWidth),660)
      if(agent) {
        const notes = page.getByLabel('Imported notes')
        const original = fs.readFileSync(path.join(dir,'notes.txt'),'utf8')
        assert.equal(await notes.inputValue(), original)
        await page.waitForFunction(()=>document.querySelector('video').readyState>=2)
        const video = page.locator('video')
        assert.equal(await video.evaluate(v=>v.videoWidth),660)
        // The exported clip draws the arrow in under half a second. Hold each
        // decoded 20 fps frame longer and replay the stroke before editing.
        const steps=[0, ...Array.from({length:11},(_,i)=>i+4), 19, 30, 45]
        const bounds=await video.boundingBox()
        const stroke={x:Math.ceil(bounds.x)+44,y:Math.ceil(bounds.y)+41,width:55,height:48}
        for(let pass=0;pass<2;pass++){
          const samples=new Set()
          for(const frame of steps) {
            await video.evaluate(async (v,frame)=>{
              const time=(frame+.5)/20
              const seeked=new Promise(resolve=>v.addEventListener('seeked',resolve,{once:true}))
              v.currentTime=time
              await seeked
              v.closest('figure').style.setProperty('--played',Math.round(100*frame/45)+'%')
              await new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)))
            },frame)
            if(frame>=4 && frame<=14)
              samples.add((await page.screenshot({clip:stroke})).toString('base64'))
            await shot(frame===0?440:frame===45?460:130)
          }
          assert.ok(samples.size>=7,'The annotation must visibly grow inside the right attachment')
        }
        await notes.focus()
        await page.keyboard.press('Control+End')
        const extra=' Keep the cap.'
        for (const piece of [' Keep',' the',' cap','.']) {
          await page.keyboard.insertText(piece)
          await shot(160)
        }
        assert.equal(await notes.inputValue(),original+extra)
      }
      assert.equal(await original.inputValue(),before)
      assert.equal(await draft.inputValue(),before)
      await shot(agent?1750:2050)
      if(agent)fs.copyFileSync(path.join(dir,frames.at(-1)[0]),path.join(output,name+'.png'))
    }
    await page.close()
    const list=frames.map(([id,ms])=>'file '+id+'\noption framerate 100\nduration '+ms/1000+'\n').join('')
    fs.writeFileSync(path.join(dir,'frames.txt'),list)
    const file = path.join(output,name+'.gif')
    execFileSync('ffmpeg',['-y','-v','error','-f','concat','-safe','0','-i','frames.txt',
      '-filter_complex','split[a][b];[a]palettegen=stats_mode=full[p];[b][p]paletteuse=dither=none:diff_mode=rectangle',
      '-fps_mode','vfr','-loop','0','-final_delay',String(frames.at(-1)[1]/10),file],{cwd:dir})
    const info=JSON.parse(execFileSync('ffprobe',['-v','error','-show_entries','stream=width,height,nb_frames,duration','-of','json',file]))
    const stream=info.streams[0]
    assert.ok(fs.readFileSync(file).includes(Buffer.from('NETSCAPE2.0\x03\x01\x00\x00','binary')))
    console.log(name,stream,fs.statSync(file).size)
    assert.equal(Number(stream.nb_frames),frames.length)
    assert.equal(stream.width,viewport.width)
    assert.equal(stream.height,viewport.height)
    assert.ok(Math.abs(Number(stream.duration)-frames.reduce((s,f)=>s+f[1],0)/1000)<0.05)
    assert.ok(fs.statSync(file).size<4000000)
  }
}
