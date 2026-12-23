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

export function ColorPicker({value,apply,close}){
  const {t,invoke}=useHub()
  const dialog=useRef(null)
  const [recent,setRecent]=useState([])
  const [color,set]=useState(()=>split(value))
  const [code,edit]=useState(value)
  const {h,s,l}=color
  const rgb=combine(color)
  const [r,g,b]=rgb.slice(1).match(/../g).map(n=>parseInt(n,16))
  const contrast=r*299+g*587+b*114>=154000?'#112132':'white'
  const update=c=>{ set(c);edit(combine(c)) }
  useLayoutEffect(()=>{
    const panel=dialog.current
    panel.showModal()
    invoke('recent_colors').then(list=>setRecent(list.map(hex)))
    return ()=>panel.close()
  },[invoke])
  function accept(v){
    invoke('remember_color',{color:parseInt(v.slice(1),16)})
    apply(v)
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
    style={{'--chosen':rgb}} onCancel={e=>{e.preventDefault();close()}}
    onPointerDown={e=>{if(e.target!==dialog.current)return
      const rect=e.currentTarget.getBoundingClientRect()
      if(e.clientX<rect.left||e.clientX>rect.right||e.clientY<rect.top||e.clientY>rect.bottom)close()}}
    onKeyDown={e=>{e.stopPropagation();if(e.key==='Enter'&&e.target.tagName!=='BUTTON'){e.preventDefault();accept(rgb)}}}>
    <div className="hue-dial" role="slider" aria-label={t('色相')} tabIndex={0}
      aria-valuenow={Math.round(h)} aria-valuemin={0} aria-valuemax={360}
      onKeyDown={e=>{
        const d={ArrowLeft:-1,ArrowRight:1,ArrowUp:1,ArrowDown:-1}[e.key]
        if(d){e.preventDefault();update({...color,h:(h+d+360)%360,s:s||100,l:l===0||l===100?50:l})}
      }}
      onPointerDown={e=>{e.currentTarget.setPointerCapture(e.pointerId);angle(e)}}
      onPointerMove={e=>{if(e.currentTarget.hasPointerCapture(e.pointerId)) angle(e)}}>
      <i style={{transform:'rotate('+h+'deg)',color:'hsl('+h+' 100% 50%)'}}/>
    </div>
    <button className="apply-ink" aria-label={t('完成')} style={{color:contrast}} onClick={()=>accept(rgb)}><I name="Check" size={23}/></button>
    <div className="ink-options">
      <div><input aria-label="HEX" value={code.toUpperCase()} maxLength={7} spellCheck={false} onFocus={e=>e.target.select()}
        onBlur={()=>edit(rgb)} onChange={e=>{
          const text=e.target.value
          edit(text)
          if(/^#?[0-9a-f]{6}$/i.test(text))set(split('#'+text.slice(-6)))
        }}/>
        <button aria-label={t('取消')} onClick={close}><I name="X" size={15}/></button>
      </div>
      {sliders.map(([id,label,v,track])=><label key={id} title={t(label)}>{id}<input type="range" min="0" max="100" step="0.1" aria-label={t(label)} value={v}
        style={{'--track':track}} onChange={e=>update({...color,[id.toLowerCase()]:e.target.valueAsNumber})}/></label>)}
      <div className="ink-recent" aria-label={t('最近颜色')}>
        {Array.from({length:10},(_,i)=>recent[i]?<button key={i} title={recent[i]} aria-label={recent[i]} style={{background:recent[i]}} onClick={()=>accept(recent[i])}/>:<i key={i}/>)}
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
