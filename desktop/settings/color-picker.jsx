import React, { useLayoutEffect, useRef, useState } from 'react'
import { I, useHub } from '../../prototype/settings'

const hex = value => '#' + value.toString(16).padStart(6, '0')
function split(value) {
  const [r,g,b] = value.slice(1).match(/../g).map(n=>parseInt(n,16)/255)
  const hi=Math.max(r,g,b), lo=Math.min(r,g,b), d=hi-lo, l=(hi+lo)/2
  const h=!d?0:hi===r?(g-b)/d:hi===g?2+(b-r)/d:4+(r-g)/d
  return {h:(h*60+360)%360,s:d ? 100*d/(1-Math.abs(2*l-1)):0,l:l*100}
}
function combine({h,s,l}) {
  const a=s/100*Math.min(l,100-l)
  function channel(i) {
    const k=(i+h/30)%12
    return Math.round((l-a*Math.max(-1,Math.min(k-3,9-k,1)))*255/100)
  }
  return hex(channel(0)*65536+channel(8)*256+channel(4))
}

// Same two radii and smooth join as the capture overlay. Keep the central
// swatch color-accurate and let the actual hue ring show through at the tip.
function GlassDrop({hue, rgb}) {
  const ref = useRef(null)
  const {values} = useHub()
  useLayoutEffect(() => {
    const canvas = ref.current
    const glass = !!canvas.closest('.native-glass')
    const size = Math.ceil(136 * window.devicePixelRatio)
    canvas.width = canvas.height = size
    const ctx = canvas.getContext('2d')
    const frame = ctx.createImageData(size, size)
    const [r,g,b] = rgb.slice(1).match(/../g).map(n=>parseInt(n,16))
    const bright = r*299+g*587+b*114 >= 154000
    const angle = hue * Math.PI / 180
    const tx = 54*Math.sin(angle), ty = -54*Math.cos(angle)
    const scale = size/136
    const limit = v=>Math.max(0,Math.min(1,v))
    const mix = (a,b,t)=>a+(b-a)*t
    for(let j=0;j<size;j++) for(let i=0;i<size;i++){
      const x=(i+.5)/scale-68, y=(j+.5)/scale-68
      const radius=Math.sqrt(x*x+y*y)
      const u=x-tx, v=y-ty
      const tip=Math.max(.001,Math.sqrt(u*u+v*v))
      const join=limit((radius-tip-31)/40+.5)
      const d=mix(41-radius,10-tip,join)+20*join*(1-join)
      if(d<=-2.5) continue
      const index=(j*size+i)*4
      const alpha=limit(d*scale+.5)
      if(!alpha){
        frame.data[index+3]=66*(1+d/2.5)
        continue
      }
      if(radius<33){
        frame.data[index]=r
        frame.data[index+1]=g
        frame.data[index+2]=b
        frame.data[index+3]=255
        continue
      }
      const rim=limit(1-d/1.35)
      const edge=limit(1-d/5)
      const nx=mix(x/(radius||1),u/tip,join)
      const ny=mix(y/(radius||1),v/tip,join)
      const light=-.52*nx-.85*ny
      const shine=rim*(.58+.37*light)+edge*edge*.32*Math.max(0,light)
      const sparkle=Math.max(0,1-((u+3.2)**2+(v+4.7)**2)/7)
      const reflect=limit(shine+sparkle*.95)
      const shade=edge*(.13-.09*light)
      const h=Math.atan2(x-6*edge*nx,6*edge*ny-y)*6/Math.PI
      function channel(c,n,shadow){
        if(!glass) return mix(c,bright?22:255,rim*.78)
        const k=(n+h+12)%12
        const tint=255*limit(Math.max(4-k,k-8)/2)
        return mix(mix(mix(c,tint,.45*join+.18*edge),shadow,shade),255,reflect)
      }
      frame.data[index]=channel(r,0,16)
      frame.data[index+1]=channel(g,8,20)
      frame.data[index+2]=channel(b,4,40)
      frame.data[index+3]=255*alpha*(glass?1-.14*join:1)
    }
    ctx.putImageData(frame,0,0)
  },[hue,rgb,values.material])
  return <canvas aria-hidden="true" ref={ref}/>
}

export function ColorPicker({value,apply,close}){
  const {t,invoke,values}=useHub()
  const dialog=useRef(null)
  const [recent,setRecent]=useState([])
  const [color,set]=useState(()=>split(value))
  const [code,edit]=useState(value)
  const {h,s,l}=color
  const rgb=combine(color)
  const changed=rgb!==value.toLowerCase()
  const [r,g,b]=rgb.slice(1).match(/../g).map(n=>parseInt(n,16))
  const contrast=r*299+g*587+b*114>=154000?'#112132':'white'
  const update=c=>{ set(c);edit(combine(c)) }
  useLayoutEffect(()=>{
    const panel=dialog.current
    panel.showModal()
    invoke('recent_colors').then(list=>setRecent(list.map(hex)))
    return ()=>panel.close()
  },[invoke])
  function accept(){
    if(changed) {
      invoke('remember_color',{color:parseInt(rgb.slice(1),16)})
      apply(rgb)
    }
    close()
  }
  function angle(e){
    const rect=e.currentTarget.getBoundingClientRect()
    const x=e.clientX-rect.left-rect.width/2,y=e.clientY-rect.top-rect.height/2
    update({h:(Math.atan2(x,-y)*180/Math.PI+360)%360,s:s||100,l:l===0||l===100?50:l})
  }
  const sliders=[
    ['S','饱和度',s,'linear-gradient(90deg,hsl('+h+' 0% '+l+'%),hsl('+h+' 100% '+l+'%))'],
    ['L','亮度',l,'linear-gradient(90deg,#000,hsl('+h+' '+s+'% 50%),#fff)']
  ]
  return <dialog ref={dialog} className="plugin-dialog color-pop" aria-label={t('自定义颜色')}
    style={{'--chosen':rgb}} onCancel={e=>{e.preventDefault();e.stopPropagation();close()}}
    onContextMenu={e=>{e.preventDefault();e.stopPropagation();close()}}
    onPointerDownCapture={e=>{
      if(e.button===2){e.preventDefault();e.stopPropagation();close();return}
      if(e.target!==dialog.current)return
      const rect=e.currentTarget.getBoundingClientRect()
      if(e.clientX<rect.left||e.clientX>rect.right||e.clientY<rect.top||e.clientY>rect.bottom)close()}}
    onKeyDown={e=>{
      e.stopPropagation()
      if(e.key==='Escape'){e.preventDefault();if(!e.repeat)close()}
      if(e.key==='Enter'&&e.target.tagName!=='BUTTON'){e.preventDefault();accept()}
    }}>
    <div className="hue-dial" role="slider" aria-label={t('色相')} tabIndex={0}
      aria-valuenow={Math.round(h)} aria-valuemin={0} aria-valuemax={360}
      onKeyDown={e=>{
        const d={ArrowLeft:-1,ArrowRight:1,ArrowUp:1,ArrowDown:-1}[e.key]
        if(d){e.preventDefault();update({...color,h:(h+d+360)%360,s:s||100,l:l===0||l===100?50:l})}
      }}
      onPointerDown={e=>{e.currentTarget.setPointerCapture(e.pointerId);angle(e)}}
      onPointerMove={e=>{if(e.currentTarget.hasPointerCapture(e.pointerId)) angle(e)}}>
      <GlassDrop hue={h} rgb={rgb}/>
      <span aria-hidden="true" className="hue-handle" style={{transform:'rotate('+h+'deg) translateY(-54px)'}}/>
    </div>

    <button className="apply-ink" disabled={!changed} data-changed={changed} data-animate={values.motion!==false}
      style={{color:contrast}} aria-label={t('完成')} onClick={accept}>
      {changed&&<I name="Check" size={34}/>}
    </button>
    <div className="ink-options">
      <div><input aria-label="HEX" value={code.toUpperCase()} maxLength={7} spellCheck={false} onFocus={e=>e.target.select()}
        onBlur={()=>edit(rgb)} onChange={e=>{
          const text=e.target.value
          edit(text)
          if(/^#?[0-9a-f]{6}$/i.test(text))set(split('#'+text.slice(-6)))
        }}/>
        <button className="dismiss-ink" aria-label={t('取消')} onClick={close}><I name="X" size={15}/></button>
      </div>
      {sliders.map(([id,label,v,track])=><label key={id} title={t(label)}>{id}<input type="range" min="0" max="100" step="0.1" aria-label={t(label)} value={v}
        style={{'--track':track}} onChange={e=>update({...color,[id.toLowerCase()]:e.target.valueAsNumber})}/></label>)}
      <div className="ink-recent" aria-label={t('最近颜色')}>
        {Array.from({length:10},(_,i)=>recent[i]?<button key={i} title={recent[i]} aria-label={recent[i]} style={{background:recent[i]}} onClick={()=>update(split(recent[i]))}/>:<i key={i}/>)}
      </div>
    </div>
  </dialog>
}

export function Pens(){
  const {values,patch,t,accent}=useHub()
  const [index,open]=useState(null)
  const colors=values.pens.map(c=>c||accent)
  const edit=(i,v)=>patch({pens:values.pens.map((c,j)=>j===i?v:c),ink:i})
  return <div className="pen-choices"><div className="hub-palette">
    {colors.map((color,i)=><button key={i} style={{'--sample':color}} aria-label={t('默认标注颜色')+' '+(i+1)}
      title={(i===0&&values.pens[0]===null?t('主题色')+' · ':'')+color} aria-pressed={values.ink===i}
      onClick={()=>patch({ink:i})} onDoubleClick={()=>open(i)}>
      {values.ink===i&&<I name="Check" size={15}/>}
    </button>)}
    <button className="freecolor" aria-label={t('更多颜色')} onClick={()=>open(values.ink)}><I name="Plus" size={14}/></button>
    </div>{values.pens[0]!==null&&<button className="reset-ink" onClick={()=>edit(0,null)}>{t('恢复主题色')}</button>}
    {index!==null&&<ColorPicker value={colors[index]} apply={v=>edit(index,v)} close={()=>open(null)}/>}
  </div>
}
