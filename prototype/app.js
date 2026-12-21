const isText=e=>!!e.target.closest('textarea,input,select,[contenteditable]')
function hideTip(){el('tip').hidden=true;clearTimeout(tipTimer)}
let tipTimer
document.addEventListener('pointerover',e=>{
 const t=e.target.closest('[data-tip]')
 if(t&&t.contains(e.relatedTarget))return
 hideTip()
 if(!cfg.tips||!t||e.pointerType==='touch')return
 tipTimer=setTimeout(()=>{
  if(!t.isConnected)return
  const r=t.getBoundingClientRect(), tip=el('tip')
  tip.innerHTML=safe(t.dataset.tip)+(t.dataset.key?' <kbd>'+safe(t.dataset.key)+'</kbd>':'')
  tip.hidden=false
  tip.style.left=clamp(r.left+(r.width-tip.offsetWidth)/2,8,innerWidth-tip.offsetWidth-8)+'px'
  tip.style.top=(r.top<54?r.bottom+9:r.top-tip.offsetHeight-8)+'px'
 },340)
})
let timer
function voicePanel(){
 return `<div class="voice"><button data-act="speak" class="listen ${playing?'playing':''}">${icon(playing?'Square':'Mic',16)}${T(playing?'结束':cfg.mode==='按住说话'?'按住说话':'开始说话')}</button>
 <input id="words" placeholder="${T('语音演示 · 不调用麦克风')}" aria-label="${T('配图文字')}" value="${safe(voiceText)}">
 <button data-act="copyText" ${setTip('复制配图文字')}>${icon('Copy',17)}</button></div>`
}
function startVoice(){
 if(playing)return
 playing=true;const b=$('.listen')
 b.classList.add('playing');b.innerHTML=icon('Square',16)+T('结束')
 el('words').placeholder=T('正在演示转写…')
 timer=setTimeout(stopVoice,3000)
}
function stopVoice(){
 if(!playing)return
 clearTimeout(timer);playing=false
 voiceText||=T(imageSource===el('mountain')?'把橙色缆车放大一点，保留雪山背景。':'把箭头指向的部分放大一点。')
 if(active==='voice'){properties();toast('这是一段可修改的示例文字')}
}
function toggleMode(mode){
 if(mode===version)return
 stopVoice();closeFly();commitText()
 version=document.body.dataset.mode=mode
 document.body.style.setProperty('--accent',cfg.accentC);topbar();toolbar()
 if(!shade.hidden)openSettings()
}
function chooseTool(id){
 if(id==='voice'&&cfg.plugins.speech!=='on'){showCenter('speech');return}
 stopVoice();closeFly();commitText();focused=-1;styled=-1;active=id
 $('main').style.cursor=id==='move'?'move':id==='text'?'text':id==='erase'?'pointer':'crosshair'
 render();toolbar()
}
function setParam(key,value){
 closeFly()
 const s=styles()
 s[key]=['font','width'].includes(key)?Number(value):value==='true'?true:value==='false'?false:value
 if(styled>=0&&ops[styled]?.id===active&&ops[styled][key]!==s[key]){
   saveHistory();ops[styled][key]=s[key];render();toolbar();return
 }
 properties()
}
function cropAgain(){
 stopVoice();commitText();closeFly()
 if(rect)lastRect=clone(rect)
 if(rect)undoRect=snapshot()
 sizing=true;rect=null;focused=styled=-1
 frame.hidden=true;stage.hidden=true;$('main').classList.add('crop');render();updateHint()
}
function cancel(){
 if(action){cancelHold();({rect,ops}=action.prev);action=draft=null;sizing=!rect;render();toolbar();return}
 if(!shade.hidden)return closeSettings()
 if(opened)return closeFly()
 if(!typing.hidden)return discardText()
 if(sizing&&!rect){
  rect=undoRect?.rect||lastRect;ops=undoRect?.ops||[];sizing=false;undoRect=null;$('main').classList.remove('crop')
  render();toolbar();return
 }
 if(focused>=0){focused=-1;render();toolbar();return}
 cropAgain()
}
function filename(){
 const base=cfg.prefix.trim().replace(/[\\/:*?"<>|]/g,'_')||'截语'
 return base+'_'+new Date().toLocaleDateString('sv-SE').replaceAll('-','')+'_'+new Date().toTimeString().slice(0,8).replaceAll(':','')+({PNG:'.png',JPEG:'.jpg',WebP:'.webp'})[cfg.format]
}
function output(){
 commitText()
 render(true)
 const out=document.createElement('canvas')
 out.width=Math.round(rect.w);out.height=Math.round(rect.h)
 out.getContext('2d').drawImage(canvas,rect.x,rect.y,rect.w,rect.h,0,0,out.width,out.height)
 render();return out
}
function encodeImage(image,mime,quality){
 const bytes=atob(image.toDataURL(mime,quality).split(',')[1])
 const data=new Uint8Array(bytes.length)
 for(let i=0;i<bytes.length;i++)data[i]=bytes.charCodeAt(i)
 return new Blob([data],{type:mime})
}
async function download(){
 if(!rect)return
 const dir=SettingsCenter.selectedFolder()
 const mime='image/'+cfg.format.toLowerCase(),quality=(cfg.quality||95)/100
 if(dir){
  try{
   const file=await SettingsCenter.saveInFolder(dir,filename(),encodeImage(output(),mime,quality))
   if(cfg.noticeSave!==false)toast(T('已保存')+' · '+dir.name+'/'+file)
  }catch{toast('无法使用这个文件夹，请重新选择')}
  return
 }
 if(cfg.folder){toast('请点击文件夹图标确认手填路径');return}
 let link=document.createElement('a')
 link.download=filename();link.href=output().toDataURL(mime,quality)
 link.click();if(cfg.noticeSave!==false)toast(T('已请求下载 · ')+cfg.format)
}
async function copy(full=false){
 if(!rect)return
 const result=output()
 try{
  // Finish PNG encoding in the user gesture. Chromium can defer toBlob until
  // another interaction when a standalone page has no scheduled paints.
  const blob=encodeImage(result,'image/png')
  await navigator.clipboard.write([new ClipboardItem({'image/png':blob})])
  if(cfg.noticeCopy!==false)toast(T(full?'全屏已复制':'截图已复制')+(voiceText?T(' · 配图文字可单独复制'):''))
  if(cfg.autoSave)download()
 }catch{toast('浏览器未允许复制，可点击「保存」下载图片')}
}
function pin(){
 const pane=el('pin'),pic=output()
 pane.innerHTML=`<div class="pinTitle">${icon('Pin',16)}${T('贴图')}<button data-act="unpin" aria-label="${T('关闭贴图')}">${icon('X',16)}</button></div>`
 pane.append(pic);pane.hidden=false
 pane.style.width=Math.min(350,innerWidth*.45)+'px'
 pane.style.left='20px';pane.style.top='88px'
 toast('拖动贴图移动 · 滚轮缩放')
}
let grab
el('pin').onpointerdown=e=>{
 if(e.target.closest('button'))return
 const p=el('pin');grab=[e.clientX-p.offsetLeft,e.clientY-p.offsetTop];p.setPointerCapture(e.pointerId)
}
el('pin').onpointermove=e=>{
 if(!grab)return
 const p=el('pin');p.style.left=clamp(e.clientX-grab[0],0,innerWidth-p.offsetWidth)+'px';p.style.top=clamp(e.clientY-grab[1],0,innerHeight-46)+'px'
}
el('pin').onpointerup=()=>grab=null
el('pin').ondblclick=()=>{if(cfg.pinClose!==false)el('pin').hidden=true}
el('pin').onwheel=e=>{e.preventDefault();if(cfg.pinZoom===false)return;const p=el('pin');p.style.width=clamp(p.offsetWidth-(e.deltaY>0?30:-30),150,innerWidth*.8)+'px'}
function importFile(file){
 if(!file||!/^image\/(png|jpeg|webp|bmp)$/.test(file.type)){toast('请选择 PNG、JPEG、WebP 或 BMP 图片');return}
 const img=new Image(),url=URL.createObjectURL(file)
 img.onload=()=>{
  URL.revokeObjectURL(url)
  if(img.width*img.height>4e7)return toast('请使用小于 4000 万像素的图片')
  $('main').classList.remove('crop');sizing=false;loadImage(img);toast('已载入本地图片')
 }
 img.onerror=()=>{URL.revokeObjectURL(url);toast('无法打开这张图片')}
 img.src=url
}
el('file').onchange=e=>{if(e.target.files.length)importFile(e.target.files[0]);e.target.value=''}
el('custom').oninput=e=>setParam(shade.hidden?'color':'defaults',e.target.value)
document.ondragover=e=>e.preventDefault()
document.ondrop=e=>{e.preventDefault();if(shade.hidden)importFile(e.dataTransfer.files[0])}
document.onpaste=e=>{if(!isText(e)&&shade.hidden&&e.clipboardData.files.length)importFile(e.clipboardData.files[0])}
document.addEventListener('pointerdown',e=>{
 hideTip()
 if(!e.target.closest('#fly,[data-act="more"],[data-act="arrowKind"],[data-act="tray"]'))closeFly()
 if(e.target.closest('[data-act="speak"]')&&cfg.mode==='按住说话'){startVoice();e.preventDefault()}
},true)
document.addEventListener('pointerup',()=>{if(cfg.mode==='按住说话')stopVoice()})
document.addEventListener('input',e=>{if(e.target.id==='words')voiceText=e.target.value})
function removeSelected(){
 if(focused<0)return
 saveHistory();ops.splice(focused,1);focused=-1;render();toolbar()
}
document.addEventListener('click',async e=>{
 hideTip()
 if(e.target===shade)return closeSettings()
 const b=e.target.closest('button')
 if(!b)return
 const {act,mode,param,val}=b.dataset
 if(mode)return toggleMode(mode)
 if(param)return setParam(param,val)
 if(tools[act])return chooseTool(act)
 if(opened==='tray'&&act!=='tray')closeFly()
 switch(act){
  case 'settings':commitText();openSettings();break
  case 'close':closeSettings();break
  case 'arrowKind':case 'more':case 'tray':openFly(act,b);break
  case 'original':loadImage(el('mountain'));break
  case 'file':el('file').click();break
  case 'reset':cropAgain();break
  case 'undo':undo();break
  case 'redo':undo(false);break
  case 'clear':if(ops.length){saveHistory();ops=[];styled=focused=-1;render();toolbar()}break
  case 'cancel':cancel();break
  case 'done':
   if(!cfg.autoCopy){if(cfg.autoSave)download();else toast('已关闭自动复制，可点击保存');break}
   copy();break
  case 'copy':copy();break
  case 'save':download();break
  case 'edit':{
    const i=focused, o=ops[i]
    if(!o)break
    prefsFor[o.id]=Object.fromEntries(Object.keys(styles(o.id)).map(k=>[k,o[k]]))
    chooseTool(o.id);styled=i
    if(o.id==='text')enterText(o.a,i)
    else toast('修改下方或侧边选项，即可更新所选标注')
    break
  }
  case 'trash':removeSelected();break
  case 'pin':pin();break
  case 'unpin':el('pin').hidden=true;break
  case 'custom':el('custom').value=shade.hidden?styles().color:cfg.color;el('custom').click();break
  case 'speak':if(cfg.mode!=='按住说话')playing?stopVoice():startVoice();break
  case 'copyText':if(!voiceText)return toast('先输入文字或体验语音演示')
    try{await navigator.clipboard.writeText(voiceText);toast('已复制配图文字')}catch{toast('浏览器未允许复制，可手动选中文字')}break
 }
})
document.addEventListener('keydown',e=>{
 if(!shade.hidden){if(e.key==='Escape')closeSettings();return}
 if(e.key==='Escape'){e.preventDefault();if(!el('pin').hidden){el('pin').hidden=true;return}cancel();return}
 if(isText(e)){
  if(e.key==='Enter'&&!e.shiftKey){e.preventDefault();if(e.target===typing)commitText();else e.target.blur()}
  return
 }
 if(action||e.repeat)return
 const key=hotkey(e)
 if(cfg.shortcut===key||cfg.additional?.includes(key)){e.preventDefault();cropAgain();return}
 if(e.key===','){e.preventDefault();openSettings();return}
 if(key==='Ctrl + O'){e.preventDefault();el('file').click();return}
 if(!rect)return
 if(e.key==='Enter'&&e.target.tagName==='BUTTON'&&e.target.matches(':focus-visible'))return
 const doKey={'Ctrl + C':copy,'Ctrl + S':download,'Enter':copy,'Ctrl + Z':()=>undo(),'Ctrl + Y':()=>undo(false),'Delete':removeSelected}
 if(doKey[key]){e.preventDefault();doKey[key]();return}
 const id=Object.keys(tools).find(k=>(cfg.toolkeys?.[k]||tools[k][2])===key)
 if(id&&(cfg.useVoice||id!=='voice')){e.preventDefault();chooseTool(id)}
})
for(const g of ['nw','n','ne','w','e','sw','s','se']){
 const node=document.createElement('i')
 node.dataset.grip=g;node.style.left=(g.includes('w')?0:g.includes('e')?100:50)+'%';node.style.top=(g.includes('n')?0:g.includes('s')?100:50)+'%'
 node.style.cursor=g+'-resize';frame.append(node)
}
$('main').onpointerdown=e=>{if(e.target!==typing)startDraw(e)}
$('main').onpointermove=moveDraw
$('main').onpointerup=e=>{endDraw(e);if(rect&&!sizing)$('main').classList.remove('crop')}
$('main').onpointercancel=()=>{cancelHold();if(action){({rect,ops}=action.prev);action=draft=null;sizing=!rect;render();toolbar()}}
$('main').ondblclick=e=>{if(sizing&&!rect&&cfg.fullDouble&&cfg.captureMode==='自由框选'){
  rect={x:0,y:0,w:canvas.width,h:canvas.height};ops=[];future=[];historyList=[];sizing=false
  $('main').classList.remove('crop');lastRect=clone(rect);render();toolbar();copy(true);return
 }if(rect&&typing.hidden&&cfg.dbl&&inside(pointer(e),rect))copy()}
$('main').oncontextmenu=e=>{e.preventDefault();if(typing.hidden)cancel()}
window.addEventListener('blur',()=>{if(action)cancel()})
window.onresize=()=>{closeFly();fit(true)}
function boot(){
 cfg=SettingsCenter.canvasConfig(SettingsCenter.baseline())
 document.documentElement.lang=SettingsCenter.localeOf(cfg.language)
 topbar()
 document.body.style.setProperty('--accent',cfg.accentC)
 loadImage(el('mountain'))
 if(document.body.hasAttribute('data-start-settings'))showCenter(document.body.hasAttribute('data-plugins')?'all':'')
}
/*material-layer*/
if(el('mountain').complete)boot();else el('mountain').onload=boot
