const canvas=el('screen'), ctx=canvas.getContext('2d',{willReadFrequently:true}), frame=el('selection'), typing=el('typing')
let scale=1, ox=0, oy=0, draft=null,typingAt, lastRect=null, undoRect=null
const clone=x=>structuredClone(x)
const view=(x,y)=>[x*scale+ox,y*scale+oy]
const pointer=e=>[(e.clientX-ox)/scale,(e.clientY-oy)/scale]
const box=([a,b],[c,d])=>({x:Math.min(a,c),y:Math.min(b,d),w:Math.abs(c-a),h:Math.abs(d-b)})
function fit(resizing=false){
 const img=imageSource
 if(!img)return
 const sample=img===el('mountain')
 scale=sample?Math.max(innerWidth/img.width,innerHeight/img.height):Math.min((innerWidth-48)/img.width,Math.max(120,innerHeight-264)/img.height)
 ox=(innerWidth-img.width*scale)/2;oy=(innerHeight-img.height*scale)/2-(sample?0:34)
 if(sample&&innerWidth<innerHeight*1.25)ox=innerWidth*.62-img.width*scale*.624
 if(resizing&&rect){
  // Keep the actual crop and its marks intact when rotating or resizing the preview.
  const maxW=innerWidth*(innerWidth<780?.91:.94),maxH=Math.max(120,innerHeight-(innerWidth<780?275:228))
  if(rect.w*scale>maxW||rect.h*scale>maxH||rect.x*scale+ox<8||rect.y*scale+oy<72||
     (rect.x+rect.w)*scale+ox>innerWidth-8||(rect.y+rect.h)*scale+oy>innerHeight-4){
   scale=Math.min(scale,maxW/rect.w,maxH/rect.h)
   ox=(innerWidth-rect.w*scale)/2-rect.x*scale
   oy=80+(maxH-rect.h*scale)/2-rect.y*scale
  }
 }
 Object.assign(canvas.style,{width:img.width*scale+'px',height:img.height*scale+'px',left:ox+'px',top:oy+'px'})
 layout()
}
function loadImage(img){
 cancelHold()
 closeFly();discardText();el('pin').hidden=true
 imageSource=img;rect=null;active='arrow';action=draft=null
 canvas.width=img.width;canvas.height=img.height
 historyList=[];ops=[];future=[];focused=styled=-1;voiceText=''
 sizing=false;undoRect=null;$('main').classList.remove('crop')
 $('main').style.cursor='crosshair'
 fit()
 if(img===el('mountain')){
  const narrow=innerWidth<780
  const w=narrow?innerWidth*.87:Math.min(innerWidth*.66,innerHeight*1.27,innerWidth>=1050?innerWidth-(innerWidth>1310?488:426):Infinity)
  const y=Math.max(90,innerHeight*.166), bottom=Math.max(y+90,innerHeight-(narrow?Math.min(262,innerHeight*.36):Math.min(220,Math.max(160,innerHeight*.268))))
  rect=box([(innerWidth/2-w/2-ox)/scale,(y-oy)/scale],[(innerWidth/2+w/2-ox)/scale,(bottom-oy)/scale])
  const point=(u,v)=>[rect.x+rect.w*u,rect.y+rect.h*v]
  const end=[Math.min(img.width*.56,point(.79,.6)[0]),Math.min(img.height*.493,point(.5,.75)[1])]
  const start=[end[0]-Math.min(212,rect.w*.30),end[1]+Math.min(80,rect.h*.18)]
  saveHistory()
  ops.push({id:'arrow',a:start,b:end,...styles('arrow')})
  styled=0
 }else{rect={x:0,y:0,w:canvas.width,h:canvas.height}}
 lastRect=clone(rect)
 render();toolbar()
}
function bounds(){
 let x=Math.max(0,-ox/scale), y=Math.max(0,-oy/scale)
 return {x,y,w:Math.min(canvas.width,(innerWidth-ox)/scale)-x,h:Math.min(canvas.height,(innerHeight-oy)/scale)-y}
}
function layout(){
 frame.hidden=!rect
 stage.hidden=!rect||!!action||sizing
 if(!rect)return
 const [x,y]=view(rect.x,rect.y),w=rect.w*scale,h=rect.h*scale
 Object.assign(frame.style,{left:x+'px',top:y+'px',width:w+'px',height:h+'px'})
 el('measure').textContent= Math.round(rect.w)+' × '+Math.round(rect.h)
 el('measure').hidden=!cfg.showMeasure
 el('measure').style.top=y<92?'10px':'-35px'
 if(stage.hidden)return
 const W=innerWidth,H=innerHeight, mid=x+w/2
 const sides=isB()&&W>=1050&&H>=616&&x>143&&W-x-w>=(W>1310?238:209)
 document.body.classList.toggle('sides',sides)
 const put=(e,X,Y)=>{
  e.style.left=Math.round(clamp(X,10,W-e.offsetWidth-10))+'px'
  e.style.top=Math.round(clamp(Y,8,H-e.offsetHeight-10))+'px'
 }
 if(sides){
  put(rail,x-rail.offsetWidth-16,Math.max(77,y+(h-rail.offsetHeight)/2))
  put(props,x+w+16,Math.max(77,y+Math.max(0,(h-props.offsetHeight)/2)))
  if(props.offsetWidth>W-x-w-22&&x+w<W-90&&active==='voice')put(props,x+w-props.offsetWidth-12,y+12)
  put(bar,mid-bar.offsetWidth/2,y+h+16+bar.offsetHeight<H?y+h+16:y+h-bar.offsetHeight-14)
 }else{
  let rows=[...(isB()?[rail]:[]),bar,...(!props.hidden?[props]:[])]
  const total=rows.reduce((s,e)=>s+e.offsetHeight+8,0)
  let top=y+h+13
  const above=(top+total>H||cfg.barPlace==='优先在上方')&&y>=total+32
  if(above){top=y-total-8;rows.reverse()}
  if(top+total>H)top=H-total
  for(const row of rows){
    put(row,mid-row.offsetWidth/2,top);top+=row.offsetHeight+8
  }
 }
 const low=Math.max(...[rail,props,bar].filter(e=>e.offsetHeight).map(e=>e.getBoundingClientRect().bottom))
 hint.hidden=!cfg.hints||low>H-49
 if(combined)queueGlass()
}
function pathArrow(g,a,b,w,kind){
 const len=Math.hypot(b[0]-a[0],b[1]-a[1]),s=Math.min(Math.max(w*4.1,13),len*.32)
 g.save();g.translate(...a);g.rotate(Math.atan2(b[1]-a[1],b[0]-a[0]))
 g.beginPath();g.moveTo(kind==='double'?s*.57:0,0);g.lineTo(kind==='open'?len:len-s*.58,0)
 if(kind==='dash')g.setLineDash([w*2.2,w*1.8])
 g.stroke();g.setLineDash([])
 function head(){g.beginPath();g.moveTo(len-s,-s*.48);g.lineTo(len,0);g.lineTo(len-s,s*.48)
  if(kind==='open')g.stroke();else{g.lineTo(len-s*.73,0);g.closePath();g.fill()}}
 head()
 if(kind==='double'){g.translate(len,0);g.rotate(Math.PI);head()}
 g.restore()
}
const fontFamily=o=>JSON.stringify(o.textFace||'Microsoft YaHei UI')
const strokeWidth=o=>o.id==='blur'?o.width*3:o.width
const textFont=o=>(o.bold?'bold ':'')+o.font+'px '+fontFamily(o)
function traceStroke(g,o){
 const pts=o.points
 g.moveTo(...o.a)
 if(!pts||pts.length<3||!o.smooth||o.smooth==='关'){
  if(pts)for(let i=1;i<pts.length;i++)g.lineTo(...pts[i])
  g.lineTo(...o.b)
  return
 }
 let [x,y]=o.a
 for(let i=1;i<pts.length;i++){
  let [u,v]=pts[i]
  if(o.smooth==='较强'&&i<pts.length-1){
   u=(pts[i-1][0]+2*u+pts[i+1][0])/4
   v=(pts[i-1][1]+2*v+pts[i+1][1])/4
  }
  g.quadraticCurveTo(x,y,(x+u)/2,(y+v)/2)
  x=u;y=v
 }
 g.lineTo(...o.b)
}
function paintMask(g,o){
 const r=objBounds(o)
 if(!r.w||!r.h)return
 g.setLineDash([])
 if(o.mask!=='cover'){
  // Keep the pixel grid fixed while the stroke grows in either direction.
  const s=o.width,x=Math.max(0,Math.floor(r.x/s)*s),y=Math.max(0,Math.floor(r.y/s)*s)
  const w=Math.min(g.canvas.width,Math.ceil((r.x+r.w)/s)*s)-x
  const h=Math.min(g.canvas.height,Math.ceil((r.y+r.h)/s)*s)-y
  if(w<=0||h<=0)return
  const tile=document.createElement('canvas')
  tile.width=Math.ceil(w/s);tile.height=Math.ceil(h/s)
  const c=tile.getContext('2d')
  c.imageSmoothingQuality='high'
  c.drawImage(g.canvas,x,y,w,h,0,0,tile.width,tile.height)
  g.imageSmoothingEnabled=o.mask==='blur'
  const pattern=g.createPattern(tile,'no-repeat')
  pattern.setTransform(new DOMMatrix().translate(x,y).scale(w/tile.width,h/tile.height))
  g.fillStyle=g.strokeStyle=pattern
 }
 if(o.points){
  g.lineWidth=strokeWidth(o)
  traceStroke(g,o);g.stroke()
 }else g.fillRect(r.x,r.y,r.w,r.h)
}
function paint(g,o){
 const {id,a,b,width:w,color,fill}=o
 const {x,y,w:width,h}=box(a,b)
 g.save();g.strokeStyle=g.fillStyle=color;g.lineWidth=w;g.lineCap='round';g.lineJoin='round'
 if(o.pattern==='dash')g.setLineDash([w*2.5,w*1.8])
 g.beginPath()
 if(id==='rect'||id==='ellipse'){
  if(id==='ellipse')g.ellipse(x+width/2,y+h/2,width/2,h/2,0,0,Math.PI*2)
  else g.roundRect(x,y,width,h,o.round?Math.min(width/4,h/4,18):0)
  fill?g.fill():g.stroke()
 }else if(id==='arrow'){
  g.shadowBlur=2;g.shadowOffsetY=1;g.shadowColor='#0006';pathArrow(g,a,b,w,o.arrow)
 }else if(id==='pen'||id==='high'){
  if(id==='high')g.globalAlpha=o.alpha??.42
  traceStroke(g,o);g.stroke()
 }else if(id==='count'){
  g.arc(...a,19,0,Math.PI*2);g.lineWidth=3;fill?g.stroke():g.fill()
  g.fillStyle=fill?color:color==='#ffffff'||color==='#ffdf39'?'#101318':'white'
  g.font='bold 23px Segoe UI';g.textAlign='center';g.textBaseline='middle';g.fillText(o.letters?String.fromCharCode(65+(o.n-1)%26):o.n,a[0],a[1])
 }else if(id==='text'){
  g.font=textFont(o)
  g.textBaseline='top';g.shadowColor='#0009';g.shadowBlur=3
  o.text.split('\n').forEach((line,i)=>g.fillText(line,a[0],a[1]+i*o.font*1.3))
 }else if(id==='blur')paintMask(g,o)
 g.restore()
}
function render(pure=false){
 ctx.clearRect(0,0,canvas.width,canvas.height)
 ctx.drawImage(imageSource,0,0)
 if(!rect)return
 ctx.save();ctx.beginPath();ctx.rect(rect.x,rect.y,rect.w,rect.h);ctx.clip()
 ops.forEach(o=>paint(ctx,o))
 if(draft&&!pure)paint(ctx,draft)
 if(!pure&&focused>=0&&ops[focused]){
  let {x,y,w,h}=objBounds(ops[focused])
  ctx.strokeStyle='white';ctx.lineWidth=2;ctx.setLineDash([6,4]);ctx.strokeRect(x-6,y-6,w+12,h+12)
 }
 ctx.restore()
}
function objBounds(o){
 if(o.id==='count')return {x:o.a[0]-19,y:o.a[1]-19,w:38,h:38}
 if(o.id==='text'){
  ctx.font=textFont(o)
  return {x:o.a[0],y:o.a[1],w:Math.max(...o.text.split('\n').map(l=>ctx.measureText(l).width)),h:o.font*1.3*o.text.split('\n').length}
 }
 if(o.points){
  let [x,y]=o.a,u=x,v=y
  for(const [a,b] of o.points){
   x=Math.min(x,a);y=Math.min(y,b);u=Math.max(u,a);v=Math.max(v,b)
  }
  const pad=strokeWidth(o)/2
  return box([x-pad,y-pad],[u+pad,v+pad])
 }
 return box(o.a,o.b)
}
const inside=(p,r,f=0)=>p[0]>=r.x-f&&p[0]<=r.x+r.w+f&&p[1]>=r.y-f&&p[1]<=r.y+r.h+f
function hit(p){
 const margin=6/scale
 return ops.findLastIndex(o=>{
  if(!inside(p,objBounds(o),margin))return false
  if(!o.points&&o.id!=='pen')return true
  const path=new Path2D()
  traceStroke(path,o)
  ctx.save();ctx.lineCap=ctx.lineJoin='round';ctx.lineWidth=strokeWidth(o)+margin*2
  const found=ctx.isPointInStroke(path,...p)
  ctx.restore()
  return found
 })
}
function snapshot(){return {ops:clone(ops),rect:clone(rect)}}
function saveHistory(item=snapshot()){
 historyList.push(item);if(historyList.length>60)historyList.shift();future=[]
}
function undo(back=true){
 const from=back?historyList:future,to=back?future:historyList
 if(!from.length)return
 to.push(snapshot());({ops,rect}=from.pop());focused=styled=-1
 render();toolbar()
}
function discardText(){typing.hidden=true;typing.value='';editing=-1}
function commitText(){
 if(typing.hidden)return
 const text=typing.value.trim()
 if(text){
  saveHistory()
  let obj={...styles('text'),id:'text',a:typingAt,b:typingAt,text}
  if(editing===-1){ops.push(obj);styled=ops.length-1}else{ops[editing]=obj;styled=editing}
 }
 discardText();render();toolbar()
}
function enterText(p,i=-1){
 const [x,y]=view(...p)
 typingAt=p;editing=i;typing.value=ops[i]?.text||''
 const s=styles('text')
 Object.assign(typing.style,{left:clamp(x,4,innerWidth-255)+'px',top:clamp(y,50,innerHeight-84)+'px',color:s.color,fontFamily:fontFamily(s),fontWeight:s.bold?'bold':'normal',fontSize:s.font*scale+'px'})
 typing.hidden=false;typing.focus()
}
let holdTimer
function cancelHold(){
 clearTimeout(holdTimer);holdTimer=undefined
}
function startDraw(e){
 if(action||!imageSource||e.button!==0||!shade.hidden)return
 if(opened){closeFly();return}
 if(!typing.hidden){commitText();return}
 if(e.detail>1)return
 const p=pointer(e),grip=e.target.dataset.grip
 if(!inside(p,bounds(),8))return
 const a={p,prev:snapshot(),mode:'tool',grip,pointerId:e.pointerId}
 if(grip){a.mode='resize'}
 else if(!rect||!inside(p,rect)){
  if(!sizing&&rect){lastRect=clone(rect)}
  a.mode='crop';ops=[];rect=box(p,p);sizing=true
 }else if(active==='move'){
  focused=hit(p);a.mode=focused<0?'move':'object'
 }else if(active==='erase'){
  let i=hit(p);if(i>=0){saveHistory();ops.splice(i,1);styled=-1;render();toolbar()}return
 }else if(active==='text'){
  let i=hit(p)
  if(ops[i]?.id==='text'){prefsFor.text={...styles('text'),color:ops[i].color,bold:ops[i].bold,font:ops[i].font,textFace:ops[i].textFace};enterText(ops[i].a,i)}
  else enterText(p)
  return
 }else if(active==='voice')return
 else {
  draft={...styles(),id:active,a:p,b:p}
  if(['pen','high','blur'].includes(active))draft.points=[p]
  if(['pen','high'].includes(active))draft.smooth=cfg.smooth??'较弱'
  if(active==='pen'||active==='blur'){
   holdTimer=setTimeout(()=>{
    holdTimer=undefined
    if(action!==a||!draft)return
    delete draft.points
    toast(draft.id==='pen'?'直线模式':'矩形马赛克')
    render()
   },1000)
  }
  if(active==='count')draft.n=cfg.increase===false?1:ops.filter(o=>o.id==='count').length+1
 }
 action=a
 $('main').setPointerCapture(e.pointerId)
 layout();render()
}
function moveDraw(e){
 if(!action||action.pointerId!==e.pointerId)return
 const {mode,p,prev,grip}=action
 let b=pointer(e),r=prev.rect,l=bounds()
 if(holdTimer!==undefined&&Math.hypot(b[0]-p[0],b[1]-p[1])*scale>3)cancelHold()
 if(mode==='tool')l=rect
 b=[clamp(b[0],l.x,l.x+l.w),clamp(b[1],l.y,l.y+l.h)]
 let dx=b[0]-p[0],dy=b[1]-p[1]
 if(mode==='crop')rect=box(p,b)
 if(mode==='resize'){
  const [x,y]=[r.x+r.w,r.y+r.h],m=34/scale
  rect=box([grip.includes('w')?Math.min(x-m,b[0]):r.x,grip.includes('n')?Math.min(y-m,b[1]):r.y],
    [grip.includes('e')?Math.max(r.x+m,b[0]):x,grip.includes('s')?Math.max(r.y+m,b[1]):y])
 }
 if(mode==='move')rect={...r,x:clamp(r.x+dx,l.x,l.x+l.w-r.w),y:clamp(r.y+dy,l.y,l.y+l.h-r.h)}
 if(mode==='object'){
  const o=prev.ops[focused],shift=([x,y])=>[x+dx,y+dy]
  ops[focused]={...o,a:shift(o.a),b:shift(o.b),points:o.points?.map(shift)}
 }
 if(draft){
  if(e.shiftKey){
   if(['rect','ellipse'].includes(active)){let d=Math.max(Math.abs(dx),Math.abs(dy));b=[p[0]+Math.sign(dx)*d,p[1]+Math.sign(dy)*d]}
   if(active==='arrow'){const ang=Math.round(Math.atan2(dy,dx)/(Math.PI/4))*Math.PI/4,len=Math.hypot(dx,dy);b=[p[0]+len*Math.cos(ang),p[1]+len*Math.sin(ang)]}
  }
  draft.b=b
  if(draft.points){
   const last=draft.points.at(-1)
   if(e.shiftKey&&draft.id!=='blur')draft.points=[p,b]
   else if(last[0]!==b[0]||last[1]!==b[1])draft.points.push(b)
  }
 }
 layout();render()
}
function endDraw(e){
 if(!action||action.pointerId!==e.pointerId)return
 cancelHold()
 moveDraw(e)
 const {mode,p,prev}=action
 const moved=Math.hypot(pointer(e)[0]-p[0],pointer(e)[1]-p[1])*scale>3
 if(mode==='crop'){
  if(rect.w*scale<34||rect.h*scale<34){rect=prev.rect;ops=prev.ops}
  else {historyList=[];future=[];lastRect=clone(rect);styled=-1}
  sizing=!rect
 }else if(mode==='tool'){
  const valid=draft.id==='blur'&&!draft.points?draft.a[0]!==draft.b[0]&&draft.a[1]!==draft.b[1]:moved||draft.points||draft.id==='count'||draft.id==='pen'
  if(valid){saveHistory(prev);ops.push(draft);styled=ops.length-1}
 }else if(moved)saveHistory(prev)
 draft=action=null
 render();toolbar()
}
