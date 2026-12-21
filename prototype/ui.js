const $=q=>document.querySelector(q), $$=q=>Array.from(document.querySelectorAll(q))
const el=id=>document.getElementById(id)
const clamp=(v,lo,hi)=>Math.max(lo,Math.min(hi,v))
const safe=s=>String(s).replaceAll('&','&amp;').replaceAll('"','&quot;').replaceAll('<','&lt;').replaceAll('>','&gt;')
const icon=(name,size=20)=>`<svg aria-hidden="true" width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round">${icons[name].map(([tag,attrs])=>`<${tag} ${Object.entries(attrs).map(([k,v])=>k+'="'+v+'"').join(' ')}/>`).join('')}</svg>`
const mosaic=`<svg aria-hidden="true" width="20" height="20" viewBox="0 0 20 20" fill="currentColor"><path d="M1 1h6v6H1zm12 0h6v6h-6zM7 7h6v6H7zM1 13h6v6H1zm12 0h6v6h-6z"/><path opacity=".3" d="M7 1h6v6H7zM1 7h6v6H1zm12 0h6v6h-6zM7 13h6v6H7z"/></svg>`
const number=`<svg width="21" height="21" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"><circle cx="12" cy="12" r="9.3"/><path d="M10 9L12.5 7.4V16M10 16H15"/></svg>`
const T=s=>SettingsCenter.tr(s,SettingsCenter.localeOf(cfg.language))
function toolGraphic(id){const img=tools[id][0];return img[0]==='<'?img:icon(img)}
const tools={
 move:['MousePointer2','选择','V','拖动选区或标注，选中标注后可删除'],
 rect:['Square','矩形','R','拖动画框，按住 Shift 画正方形'],
 ellipse:['Circle','椭圆','O','拖动画圆，按住 Shift 画正圆'],
 arrow:['ArrowUpRight','箭头','A','拖动画箭头，按住 Shift 锁定方向'],
 pen:['Pencil','画笔','P','按住一秒画直线'],
 high:['Highlighter','荧光笔','H','拖动涂画，按住 Shift 画直线'],
 text:['Type','文字','T','点击选区输入文字，回车确认'],
 count:[number,'序号','N','点击选区，按顺序添加编号'],
 blur:[mosaic,'马赛克','M','长按一秒切换矩形马赛克'],
 erase:['Eraser','橡皮擦','E','点击标注即可整笔擦除'],
 voice:['Mic','语音','G','体验口述配图流程，演示不会开启麦克风']
}
const commands={undo:['Undo2','撤销','Ctrl Z'],redo:['Redo2','重做','Ctrl Y'],pin:['Pin','贴图',''],save:['Download','保存','Ctrl S'],cancel:['X','取消','Esc'],done:['Check','完成','Enter'],settings:['Settings','设置中心',','],file:['ImagePlus','换图','Ctrl O'],reset:['ScanLine','重新框选',''],more:['Ellipsis','更多工具',''],copy:['Copy','复制','Ctrl C'],trash:['Trash2','删除标注','Del'],original:['Image','恢复示例',''],close:['X','关闭','Esc']}
let cfg,version=document.body.dataset.mode
let active='arrow',opened='',focused= -1,voiceText='',playing=false
let historyList=[],future=[],ops=[],imageSource,rect,action,editing=-1,styled=-1
let prefsFor={},sizing=false
const isB=()=>version==='B'
const combined=version==='C'
function styles(id=active) {
 return prefsFor[id]??={width:id==='high'?26:id==='blur'?(cfg.maskSize||16):cfg.thick,color:cfg.color,
  pattern:cfg.lineStyle==='虚线'?'dash':'solid',arrow:({'线形':'open','双向':'double','虚线':'dash'})[cfg.arrowHead]||'solid',
  fill:['rect','ellipse'].includes(id)&&!!cfg.filled,round:!!cfg.rounded,font:cfg.typeSize,bold:cfg.bold!==false,
  mask:({'模糊':'blur','纯色遮盖':'cover'})[cfg.mask]||'pixel',alpha:(cfg.highAlpha||42)/100,
  textFace:({'等线':'DengXian','楷体':'KaiTi'})[cfg.font]||(cfg.font==='微软雅黑'?'Microsoft YaHei UI':cfg.font),letters:cfg.series==='字母'}
}
const setTip=(name,key='')=>`aria-label="${safe(T(name))}" data-tip="${safe(T(name))}" data-key="${safe(key)}"`
function btn(id,{label=false,kind='',selected=false,disabled=false}={}){
 let [img,name,hotkey]=tools[id]||commands[id]
 name=T(name)
 if(cfg.toolkeys?.[id])hotkey=cfg.toolkeys[id]
 return `<button class="tool ${kind} ${selected?'on':''}" data-act="${id}" ${setTip(name,hotkey)} ${disabled?'disabled':''} ${tools[id]?'aria-pressed="'+selected+'"':''}>${img[0]==='<'?img:icon(img)}${label?'<span>'+name+'</span>':''}</button>`
}
const div=' <i class="divider"></i> '
const bar=el('bar'),rail=el('rail'),props=el('properties'),fly=el('fly'),hint=el('hint'),stage=el('stage'),shade=el('shade')
function topbar(){
 if(!combined)materialPicker()
 el('typing').placeholder=T('输入文字')
 el('typing').setAttribute('aria-label',T('输入标注文字'))
 if(combined){
  document.title=T('截语 · 截图与标注')
  el('variants').setAttribute('aria-label','工具栏材质')
  materialPicker()
 }else{
 el('variants').innerHTML=['A','B'].map((v,i)=>`<button data-mode="${v}" aria-pressed="${v===version}" class="${v===version?'on':''}">${icon(i?'Moon':'Sun',16)}${v} · ${i?'暗房':'明净'}</button>`).join('')
 document.title='截语 · '+(isB()?'B 暗房':'A 明净')
 }
 el('actions').innerHTML=btn('file',{label:true})+btn('reset',{label:true})+div+btn('settings',{label:true})
}
function colorRow(color,key='color'){
 const swatches=cfg.swatches
 return `<div class="colors">${swatches.map((c,i)=>`<button data-param="${key}" data-val="${c}" class="swatch ${c===color?'chosen':''}" style="--c:${c};color:${[0,3].includes(i)?'#193547':'white'}" ${setTip(i?'#'+c.slice(1):T('主题色'))}>${c===color?icon('Check',14):''}</button>`).join('')}<button data-act="custom" class="swatch rainbow ${swatches.includes(color)?'':'chosen'}" ${setTip('自定义颜色')}>${icon('Plus',14)}</button></div>`
}
const thicknesses=id=>id==='blur'?[6,12,16,24]:id==='high'?[12,20,26,36]:[2,5,8,12]
function group(label,body){
 return `<div class="property"><small>${T(label)}</small><div class="choices">${body}</div></div>`
}
function opt(key,id,name,html){
 return `<button data-param="${key}" data-val="${id}" class="choice ${String(styles()[key])===String(id)?'on':''}" ${setTip(name)}>${html||T(name)}</button>`
}
const arrowIcon=type=>`<svg width="34" height="19" viewBox="0 0 38 20"><path d="M3 10H32" fill="none" stroke="currentColor" stroke-width="2.3" stroke-linecap="round" ${type==='dash'?'stroke-dasharray="4 4"':''}/><path d="${type==='open'?'M26 3L35 10L26 17':'M24 4L36 10L24 16Z'+(type==='double'?'M14 4L2 10L14 16Z':'')}" fill="${type==='open'?'none':'currentColor'}" stroke="currentColor" stroke-width="2" stroke-linejoin="round"/></svg>`
const lineLabels={solid:'实心箭头',open:'线形箭头',double:'双向箭头',dash:'虚线箭头'}
function getArrowChoices(){return Object.entries(lineLabels).map(([type,name])=>opt('arrow',type,name,arrowIcon(type))).join('')}
function getStyles(){
 const s=styles()
 if (active==='move')return focused>=0?`<button data-act="edit" class="textbtn">${icon('SquarePen',16)}${T('编辑')} ${T(tools[ops[focused].id][1])}</button><button data-act="trash" class="textbtn danger">${icon('Trash2',16)}${T('删除标注')}</button>`:''
 if (active==='erase')return `<button data-act="clear" class="textbtn danger">${icon('Trash2',16)}${T('清空标注')}</button>`
 if (active==='voice')return voicePanel()
 let items=''
 if(active==='arrow')items+=group('箭头样式',isB()?getArrowChoices():`<button class="picker" data-act="arrowKind" ${setTip('箭头样式')}>${arrowIcon(s.arrow)}${icon('ChevronDown',14)}</button>`)
 if(['rect','ellipse'].includes(active)){
  items+=group('形状',opt('fill',false,'描边')+opt('fill',true,'填充')+(active==='rect'?opt('round',!s.round,'圆角',icon('SquareRoundCorner',18)).replace('class="choice ','class="choice '+(s.round?'on ':'')):''))
 }
 if(active==='text')items+=group('字号',[20,28,32,48].map(v=>opt('font',v,v+' 像素',v)).join('')+opt('bold',!s.bold,'粗体',icon('Bold',17)).replace('class="choice ','class="choice '+(s.bold?'on ':'')))
 if(active==='blur')items+=group('遮挡方式',opt('mask','pixel','马赛克')+opt('mask','blur','模糊')+opt('mask','cover','遮盖'))
 if(active==='count')items+=group('序号',opt('fill',false,'实心','❶')+opt('fill',true,'空心','①'))
 if(!['text','count'].includes(active))items+=group(active==='blur'?'强度':'粗细',thicknesses(active).map((v,i)=>opt('width',v,v+' 像素',`<i class="dot" style="width:${4+3.3*i}px;height:${4+3.3*i}px"></i>`)).join(''))
 if(active!=='blur'||s.mask==='cover')items+=group('颜色',colorRow(s.color))
 if(['pen','rect','ellipse'].includes(active))items+=group('线型',opt('pattern','solid','实线','<i class="line"></i>')+opt('pattern','dash','虚线','<i class="line dashed"></i>'))
 return items
}
function toolbar(){
 const b=isB()
 const base=cfg.order||['move','rect','ellipse','arrow','pen','high','text','count','blur','erase']
 const visible=base.filter(i=>!cfg.invisible?.includes(i))
 const ids=b||cfg.compact?visible.filter(i=>!['high','ellipse','erase'].includes(i)):visible
 const drawButtons=ids.map(id=>btn(id,{selected:active===id,label:b})).join('')+
  ((ids.length<visible.length)?btn('more',{label:b,selected:!ids.includes(active)&&active!=='voice'}):'')
 const ai=cfg.useVoice&&cfg.plugins.speech!=='off'?btn('voice',{label:true,selected:active==='voice',kind:'speak'}):''
 const undo=btn('undo',{disabled:!historyList.length})+btn('redo',{disabled:!future.length})
 const actions=btn('pin',{label:b})+btn('save',{label:b})+div+btn('cancel')+btn('done',{label:true,kind:'done'})
 rail.innerHTML=b?drawButtons:''
 bar.innerHTML=(b?'':drawButtons+div)+undo+div+(ai?ai+div:'')+actions
 properties()
}
function properties(){
 const body=getStyles()
 props.innerHTML=body? (isB()?`<div class="propHead"><b>${T(tools[active][1])}</b><kbd>${cfg.toolkeys[active]}</kbd></div>`:'')+body:''
 props.hidden=!body
 props.classList.toggle('speech',active==='voice')
 updateHint()
 layout()
}
function updateHint(){
 hint.innerHTML=!rect?T(cfg.fullDouble?'按住鼠标拖动框选区域，双击复制全屏':'按住鼠标拖动框选区域'):`<span>${T(tools[active][3])}</span>${cfg.dbl?'<span>'+T('双击复制')+'</span>':''}<span><kbd>Esc</kbd> ${T('取消')}</span>`
 hint.hidden=!!rect&&!cfg.hints
}
function openFly(id,target){
 if(opened===id)return closeFly()
 opened=id
 if(id==='arrowKind')fly.innerHTML=Object.keys(lineLabels).map(k=>opt('arrow',k,lineLabels[k],arrowIcon(k)+T(lineLabels[k])+(styles().arrow===k?icon('Check',15):''))).join('')
 if(id==='more')fly.innerHTML=['ellipse','high','erase'].filter(k=>!cfg.invisible?.includes(k)).map(k=>btn(k,{label:true,selected:active===k})).join('')
 if(id==='tray')fly.innerHTML=['reset','file','original','settings'].map(k=>btn(k,{label:true})).join('')
 fly.hidden=false
 let r=target.getBoundingClientRect(),w=fly.offsetWidth,h=fly.offsetHeight
 let left=r.x+r.width/2-w/2,top=r.bottom+h+10>innerHeight?r.top-h-8:r.bottom+8
 if(id==='tray')left=r.x
 if(id==='more'&&document.body.classList.contains('sides')){left=r.right+16;top=r.top-h+40}
 if(id==='arrowKind'&&props.offsetLeft>w+20&&top<r.y){
  left=props.offsetLeft-w-12;top=props.offsetTop+props.offsetHeight-h
  if(left+w>bar.offsetLeft)top=bar.offsetTop-h-8
 }
 fly.style.left=clamp(left,10,innerWidth-w-10)+'px'
 fly.style.top=clamp(top,8,innerHeight-h-8)+'px'
 if(combined)queueGlass()
}
function closeFly(){opened='';fly.hidden=true}
let toastHandle
function toast(text){
 clearTimeout(toastHandle)
 el('notice').textContent=T(text)
 el('notice').hidden=false
 toastHandle=setTimeout(()=>el('notice').hidden=true,2600)
}
