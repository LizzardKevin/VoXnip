import React, { useLayoutEffect, useRef, useState } from 'react'
import { useHub } from '../../prototype/settings'
import { Glyph as I } from './glyph'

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

// The same two circles and smooth join as the native editor. Both the
// silhouette and highlights rotate with the tip. Only the pigment changes.
// Supersampling keeps the rotated edges smooth even at 100% desktop scale.
function GlassDrop({ hue, rgb, bright }) {
  const { glass } = useHub()
  const darkRim = !glass && bright
  const fill = useRef(null)
  const surface = useRef(null)
  useLayoutEffect(() => {
    const canvas = surface.current
    const size = Math.ceil(136 * Math.max(2, devicePixelRatio))
    const scale = size / 136
    canvas.width = canvas.height = size
    const ctx = canvas.getContext('2d')
    const mask = ctx.createImageData(size, size)
    const shine = ctx.createImageData(size, size)
    const limit = (n) => Math.max(0, Math.min(1, n))
    const white = darkRim ? 22 : 255
    for (let j = 0; j < size; j++) for (let i = 0; i < size; i++) {
      const x = (i + 0.5) / scale - 68
      const y = (j + 0.5) / scale - 68
      const radius = Math.sqrt(x*x + y*y)
      const tip = Math.sqrt(x*x + (y+54)**2)
      const blend = limit((radius - tip - 31) / 40 + 0.5)
      const d = 41 - radius + (radius - tip - 31) * blend + 20 * blend * (1 - blend)
      if (d <= -2.5) continue
      const k = (j * size + i) * 4
      const alpha = limit(d * scale + 0.5)
      const rim = limit(1 - d / 1.35)
      const edge = limit(1 - d / 5)
      mask.data[k + 3] = 255 * alpha * (glass ? 1 - blend * 0.12 - 0.08 * edge : 1)
      if (!alpha) {
        shine.data[k + 3] = 66 * (1 + d / 2.5)
        continue
      }
      if (d >= 8) continue
      const nx = x * ((1 - blend) / radius + blend / tip)
      const ny = y * (1 - blend) / radius + (y + 54) * blend / tip
      const light = -0.52 * nx - 0.85 * ny
      const sparkle = Math.max(0, 1 - ((x + 3.2)**2 + (y + 58.7)**2) / 7)
      const highlight = glass
        ? limit(rim * (0.58 + 0.37 * light) + edge**2 * 0.32 * Math.max(0, light) + sparkle * 0.95)
        : rim * 0.78
      const shade = glass ? edge * (0.13 - 0.09 * light) * (1 - highlight) : 0
      const opacity = highlight + shade
      if (!opacity) continue
      shine.data[k] = (white * highlight + 16 * shade) / opacity
      shine.data[k + 1] = (white * highlight + 20 * shade) / opacity
      shine.data[k + 2] = (white * highlight + 40 * shade) / opacity
      shine.data[k + 3] = 255 * alpha * opacity
    }
    ctx.putImageData(mask, 0, 0)
    fill.current.style.maskImage = 'url(' + canvas.toDataURL() + ')'
    ctx.putImageData(shine, 0, 0)
  }, [glass, darkRim])

  // Keep the 33px centre color-accurate. Only the tip admits the wheel hue.
  const pigment = glass ? `linear-gradient(hsl(${hue} 100% 50% / .46) 12px, transparent 34px), ${rgb}` : rgb
  return (
    <div className="drop-carrier" style={{ transform: 'rotate(' + hue + 'deg)' }} aria-hidden="true">
      <i ref={fill} style={{ background: pigment }} />
      <canvas ref={surface} />
      <span className="hue-handle" />
    </div>
  )
}

export function ColorPicker({value,apply,close}){
  const {t,invoke,values}=useHub()
  const dialog=useRef(null)
  const origin=useRef(null)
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
    const x=e.clientX-origin.current.x, y=e.clientY-origin.current.y
    update({h:(Math.atan2(x,-y)*180/Math.PI+360)%360,s:s||100,l:l===0||l===100?50:l})
  }
  const sliders=[
    ['S','饱和度',s,'linear-gradient(90deg,hsl('+h+' 0% '+l+'%),hsl('+h+' 100% '+l+'%))'],
    ['L','亮度',l,'linear-gradient(90deg,#000,hsl('+h+' '+s+'% 50%),#fff)']
  ]
  return <dialog ref={dialog} className="plugin-dialog color-pop" aria-label={t('自定义颜色')}
    onCancel={e=>{e.preventDefault();e.stopPropagation();close()}}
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
      onPointerDown={e=>{
        if (e.button !== 0 || !e.isPrimary) return
        e.currentTarget.setPointerCapture(e.pointerId)
        const rect = e.currentTarget.getBoundingClientRect()
        origin.current = { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 }
        angle(e)
      }}
      onPointerMove={e=>{if(e.isPrimary && e.currentTarget.hasPointerCapture(e.pointerId)) angle(e)}}>
      <GlassDrop hue={h} rgb={rgb} bright={contrast !== 'white'}/>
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
        style={{'--track':track,'--chosen':rgb}} onChange={e=>update({...color,[id.toLowerCase()]:e.target.valueAsNumber})}/></label>)}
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
