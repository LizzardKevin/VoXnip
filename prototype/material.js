// Standalone M1 glass study. Only the small area below each control is sampled.
// The export canvas never receives a composited UI layer.
const noTransparency = matchMedia('(prefers-reduced-transparency: reduce), (forced-colors: active)')
let material = 'auto', blocked = false, slowPasses = 0, paintRequest = 0
let lens
function materialPicker(){
 const glass = material!=='solid'&&!noTransparency.matches&&!blocked
 document.body.dataset.material=glass?'glass':'solid'
 if(!combined)return
 el('variants').innerHTML=[['glass','Layers','液态玻璃'],['solid','Square','纯色']].map(([key,ic,name])=>{
  const on=(key==='glass')===glass
  return `<button data-material-choice="${key}" aria-pressed="${on}" class="${on?'on':''}">${icon(ic,16)}${T(name)}</button>`
 }).join('')
 if(!glass){
  cancelAnimationFrame(paintRequest)
  $$('canvas.lens').forEach(node=>node.remove())
 }else queueGlass()
}
function switchMaterial(value){
 material=value
 if(value!=='solid'){slowPasses=0;blocked=false}
 materialPicker()
 if(noTransparency.matches&&value!=='solid')toast('系统要求减少透明效果，已使用纯色')
 if(!shade.hidden)updateCenter()
}
noTransparency.addEventListener('change',materialPicker)
function solidFallback(){
 blocked=true
 materialPicker()
 if(!shade.hidden)updateCenter()
 toast('当前图形性能不足，已切换为纯色')
}
function lensRenderer(){
 const tile=new OffscreenCanvas(1,1), input=document.createElement('canvas')
 const gl=tile.getContext('webgl2',{alpha:false,antialias:false,depth:false,powerPreference:'low-power'})
 if(!gl)return null
 tile.addEventListener('webglcontextlost',()=>{
  lens=null
  if(document.body.dataset.material==='glass')solidFallback()
 })
 const program=gl.createProgram()
 function compile(kind,src){
  const shader=gl.createShader(kind)
  gl.shaderSource(shader,src);gl.compileShader(shader)
  if(!gl.getShaderParameter(shader,gl.COMPILE_STATUS))throw Error(gl.getShaderInfoLog(shader))
  gl.attachShader(program,shader);gl.deleteShader(shader)
 }
 compile(gl.VERTEX_SHADER,`#version 300 es
 void main(){
   vec2 p=vec2((gl_VertexID<<1)&2,gl_VertexID&2);
   gl_Position=vec4(p*2.-1.,0.,1.);
 }`)
 compile(gl.FRAGMENT_SHADER,`#version 300 es
 precision highp float;
 uniform sampler2D photo;
 uniform vec2 size;
 uniform float radius;
 uniform float pad;
 out vec4 outColor;
 void main(){
   vec2 p=vec2(gl_FragCoord.x,size.y-gl_FragCoord.y);
   vec2 local=p-size*0.5;
   vec2 d=abs(local)-size*0.5+radius;
   vec2 n=max(d,0.);
   float edge=radius-length(n)-min(max(d.x,d.y),0.);
   vec2 normal=length(n)>.01?normalize(n)*sign(local):vec2(0.);
   float curve=1.-smoothstep(.0,min(radius,13.),edge);
   float pull=(curve*curve*14.+curve*7.);
   vec2 uv=(p+pad-normal*pull-local*.022)/(size+pad*2.);
   vec2 blur=vec2(mix(5.8,1.2,curve))/(size+pad*2.);
   vec3 rgb=texture(photo,uv).rgb*2.;
   for(int i=0;i<12;++i){
     float a=float(i)*2.399963;
     vec2 dist=vec2(cos(a),sin(a))*sqrt((float(i)+.5)/12.);
     rgb+=texture(photo,uv+dist*blur).rgb;
   }
   rgb/=14.;
   float luma=dot(rgb,vec3(.2126,.7152,.0722));
   rgb=mix(vec3(luma),rgb,1.36);
   float light=dot(normal,normalize(vec2(-.52,-.86)));
   vec3 ink=vec3(.07,.087,.108);
   vec3 tint=mix(ink,rgb,(.35+.28*curve)/(1.+luma*.54));
   float shine=.035+.15*pow(abs(light),5.)+.045*max(0.,light);
   tint+=vec3(.93,.98,1.)*(shine*curve+.04*(1.-p.y/size.y));
   tint+=.33*exp(-abs(edge-1.)*1.9)*(.48+.52*abs(light));
   outColor=vec4(tint,1.);
 }`)
 gl.linkProgram(program)
 if(!gl.getProgramParameter(program,gl.LINK_STATUS))throw Error(gl.getProgramInfoLog(program))
 gl.useProgram(program)
 const tex=gl.createTexture();gl.bindTexture(gl.TEXTURE_2D,tex)
 gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_MIN_FILTER,gl.LINEAR)
 gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_MAG_FILTER,gl.LINEAR)
 for(const k of [gl.TEXTURE_WRAP_S,gl.TEXTURE_WRAP_T])gl.texParameteri(gl.TEXTURE_2D,k,gl.CLAMP_TO_EDGE)
 const dim=gl.getUniformLocation(program,'size'),rad=gl.getUniformLocation(program,'radius')
 const pad=24
 gl.uniform1f(gl.getUniformLocation(program,'pad'),pad)
 const g=input.getContext('2d',{alpha:false,willReadFrequently:true})
 return node=>{
  const {x,y,width:w,height:h}=node.getBoundingClientRect()
  if(!w||!h)return
  let layer=node.querySelector('canvas.lens')
  if(!layer){
   layer=document.createElement('canvas')
   layer.className='lens'
   layer.setAttribute('aria-hidden','true')
   node.prepend(layer)
  }
  if(tile.width!==Math.round(w)||tile.height!==Math.round(h)){
   tile.width=Math.round(w);tile.height=Math.round(h)
  }
  input.width=tile.width+pad*2;input.height=tile.height+pad*2
  g.fillStyle='#232e40';g.fillRect(0,0,input.width,input.height)
  g.drawImage(canvas,ox-x+pad,oy-y+pad,canvas.width*scale,canvas.height*scale)
  const pixels=g.getImageData(0,0,input.width,input.height)
  gl.texImage2D(gl.TEXTURE_2D,0,gl.RGBA,input.width,input.height,0,gl.RGBA,gl.UNSIGNED_BYTE,pixels.data)
  gl.viewport(0,0,tile.width,tile.height)
  gl.uniform2f(dim,tile.width,tile.height)
  gl.uniform1f(rad,Math.min(h*.5,parseFloat(getComputedStyle(node).borderTopLeftRadius)))
  gl.drawArrays(gl.TRIANGLES,0,3)
  layer.width=tile.width;layer.height=tile.height
  layer.getContext('bitmaprenderer').transferFromImageBitmap(tile.transferToImageBitmap())
 }
}
function queueGlass(){
 if(document.body.dataset.material!=='glass')return
 cancelAnimationFrame(paintRequest)
 paintRequest=requestAnimationFrame(()=>{
  if(!imageSource||action||sizing||!shade.hidden)return
  try{
   if(!lens)lens=lensRenderer()
   if(!lens)return solidFallback()
   const start=performance.now()
   for(const node of [bar,props,fly]){
    if(node.hidden)continue
    lens(node)
   }
   // Sample active paints only. Background tab throttling is not a slow GPU.
   if(material==='auto')requestAnimationFrame(()=>{
    if(material!=='auto'||blocked||document.hidden||noTransparency.matches)return
    slowPasses=performance.now()-start>50?slowPasses+1:0
    if(slowPasses>=3)solidFallback()
   })
  }catch{solidFallback()}
 })
}
document.addEventListener('pointermove',e=>{
 if(document.body.dataset.material!=='glass')return
 const node=e.target.closest('#bar,#properties,#fly')
 if(node)node.style.setProperty('--light',Math.round(e.clientX-node.offsetLeft)+'px')
})

document.addEventListener('click',e=>{
 const choice=e.target.closest('[data-material-choice]')
 if(choice)switchMaterial(choice.dataset.materialChoice)
})
let pluginEntry=''
function updateCenter(){
 SettingsCenter.show(el('hub'),{
  cfg,material,packs:skillPacks,startPage:pluginEntry?6:0,startDetail:pluginEntry==='all'?'':pluginEntry,
  toolName:id=>tools[id][1],toolIcon:id=>toolGraphic(id),
  glass:document.body.dataset.material==='glass',
  apply:(v,delta)=>{
   cfg=structuredClone(SettingsCenter.canvasConfig(v))
   for(const key of Object.keys(delta))applyCfg(key,cfg[key])
   if(['brand','pens','ink'].some(k=>k in delta))applyCfg('color',cfg.color)
  },
  replace:values=>{cfg=structuredClone(SettingsCenter.canvasConfig(values));prefsFor={};applyCfg('tips',cfg.tips)},
  choose:switchMaterial, fallback:solidFallback, close:closeSettings, hotkey, icon, filename,
  logo:document.querySelector('.brand svg').outerHTML
 })
}
function showCenter(target=''){
 pluginEntry=target
 closeFly();hideTip();el('notice').hidden=true
 if(!el('scene')){
  const scene=el('mountain').cloneNode()
  scene.id='scene';scene.hidden=false;scene.alt=''
  document.body.prepend(scene)
 }
 document.body.classList.add('in-settings')
 shade.hidden=false
 document.title=T('截语 · 设置中心')
 updateCenter()
}
