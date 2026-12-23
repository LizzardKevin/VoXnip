import React,{useRef,useState,useLayoutEffect} from 'react'
import {createPortal} from 'react-dom'
import {themes,colorsOf,lightInk} from './catalog'
import {I,useHub} from './settings'

// Use the persisted theme key as the single visible and accessible label.
const marks={
 ChatGPT:<g stroke="currentColor" strokeWidth="1.7" fill="none" strokeLinecap="round" strokeLinejoin="round">
  {[0,60,120,180,240,300].map(angle=>
   <path key={angle} transform={`rotate(${angle} 12 12)`} d="M8.6 13.96V6.9a4.88 4.88 0 0 1 9.4-1.84"/>
  )}
 </g>,
 Claude:<>
  {[[-5,10.9],[26,9.5],[60,11.2],[92,10.1],[124,11],[159,9.7],[193,11.4],[224,9.8],[257,11.1],[288,9.5],[321,11]].map(([angle,length])=>
   <path key={angle} transform={`translate(12 12) rotate(${angle})`}
    d={`M-1.07.7 -.71 ${.5-length}q0-.45.38-.5l1.05.13q.33.03.31.51L1.05.8Z`}/>
  )}
 </>,
 Gemini:<path d="M11.6 1a.43.43 0 0 1 .85.04c.8 5.43 5.12 9.73 10.52 10.54a.43.43 0 0 1 0 .85c-5.37.77-9.73 5.07-10.54 10.54a.43.43 0 0 1-.86 0C10.8 17.53 6.49 13.22 1 12.42a.43.43 0 0 1 0-.85C6.49 10.8 10.8 6.5 11.6 1Z"/>,
 WorkBuddy:<>
  <path fill="var(--partner,currentColor)" d="M.9 11.5A11.12 11.12 0 0 1 17.2 2.15q-1.85 2-2.85 5.04A26 26 0 0 0 6.8 11.6q-3.1-.77-5.9-.1Z"/>
  <path fillRule="evenodd" d="M5.5 21.05Q4.1 17.6 7.45 15.5l9.05-5.12q4.45-2.34 6.55 2.04a11.12 11.12 0 0 1-17.55 8.63ZM10.1 16.8a.97.97 0 0 0-1.66.98l.91 1.55a.97.97 0 0 0 1.67-.97Zm5.95-3.39a.97.97 0 0 0-1.66.97l.91 1.56a.97.97 0 0 0 1.66-.98Z"/>
  <path opacity=".52" d="M.9 12.75a13 13 0 0 1 4.95.01 7.1 7.1 0 0 0-1.99 6.8A11 11 0 0 1 .9 12.75Zm15-5.89a18 18 0 0 1 2.4-4.07 11.16 11.16 0 0 1 4.44 6.29 6.85 6.85 0 0 0-6.84-2.22Z"/>
 </>,
 GitHub:<path d="M12 .94a11.1 11.1 0 0 0-3.61 21.58q.69.19.69-.54v-1.96c-3.19.78-3.91-1.33-3.91-1.33-.53-1.25-1.13-1.6-1.46-1.87-.65-.5-.09-.75.53-.58.93.19 1.42.93 1.89 1.55.89 1.23 2.23.97 3.01.62a3.45 3.45 0 0 1 .83-1.81c-2.99-.38-5.37-1.54-5.37-5.51a4.34 4.34 0 0 1 1.32-3.23c-.33-1.08-.19-2.31.23-3.15 1.26.05 2.34.6 3.17 1.17a12.8 12.8 0 0 1 5.36 0c.83-.57 1.91-1.12 3.17-1.17.42.84.56 2.07.23 3.15a4.34 4.34 0 0 1 1.32 3.23c0 3.97-2.38 5.13-5.37 5.51.73.61.95 1.58.95 2.52v2.86q0 .73.69.54A11.1 11.1 0 0 0 12 .94Z"/>,
 WeChat:<>
  <path fillRule="evenodd" d="M16.52 8.16c-4.77-.32-9.03 2.59-8.97 7.38-.73-.03-1.36-.15-2.07-.37L2.62 16.7l.72-2.62A6.43 6.43 0 0 1 .65 9.04c0-3.79 3.51-6.74 8-6.74 4.02 0 7.28 2.52 7.87 5.86ZM4.82 7.02a1.1 1.1 0 1 0 2.2 0 1.1 1.1 0 1 0-2.2 0Zm5.48 0a1.1 1.1 0 1 0 2.2 0 1.1 1.1 0 1 0-2.2 0Z"/>
  <path fillRule="evenodd" d="M16 9.32c4.04 0 7.26 2.69 7.26 6.01 0 1.91-.88 3.33-2.51 4.6l.68 2.35-2.64-1.38a9.5 9.5 0 0 1-2.79.44c-4.07 0-7.25-2.69-7.25-6.01S11.93 9.32 16 9.32Zm-3.37 4.28a1 1 0 1 0 2 0 1 1 0 1 0-2 0Zm4.76 0a1 1 0 1 0 2 0 1 1 0 1 0-2 0Z"/>
 </>
}
export function Themes({value,change}){
 const {t}=useHub()
 return <div className="themes">{Object.entries(themes).map(([id,color])=>
  <button key={id} aria-pressed={value===id} title={t('配色参考')+' · '+id}
   style={{'--brand':color,'--mark':lightInk[id][0],'--detail':lightInk[id][1]}} onClick={()=>change(id)}>
   <i aria-hidden="true" className="brand-mark">
    <svg viewBox="0 0 24 24" fill="currentColor">{marks[id]}</svg>
   </i>
   <span className={id.length>8?'long-name':undefined}>{id}</span>
  </button>
 )}</div>
}
export function Pens(){
 const {values,patch,t}=useHub()
 const colors=colorsOf(values)
 const edit=(i,v)=>patch({pens:values.pens.map((c,j)=>j===i?v:c),ink:i})
 return <div className="pen-choices"><div className="hub-palette">
 {colors.map((color,i)=><button key={i} style={{'--sample':color}} aria-label={t('默认标注颜色')+' '+(i+1)} title={(i===0&&values.pens[0]===null?t('主题色')+' · ':'')+color} aria-pressed={values.ink===i}
  onClick={()=>{patch({ink:i})}} onDoubleClick={e=>e.currentTarget.querySelector('input').click()}>
   {values.ink===i&&<I name="Check" size={15}/>}
   <input type="color" tabIndex={-1} aria-label={t('编辑色板')+' '+(i+1)} value={color} onClick={e=>e.stopPropagation()} onInput={e=>edit(i,e.target.value)}/>
  </button>)}
  <label className="freecolor" title={t('更多颜色')}><I name="Plus" size={14}/><input type="color" aria-label={t('自定义标注颜色')} value={colors[values.ink]} onInput={e=>edit(values.ink,e.target.value)}/></label>
  </div>{values.pens[0]!==null&&<button className="reset-ink" onClick={()=>edit(0,null)}>{t('恢复主题色')}</button>}</div>
}
export function ToolGlyph({id}){
 const {api,values}=useHub()
 return <span aria-hidden="true" className="tool-glyph" dangerouslySetInnerHTML={{__html:api.toolIcon(id,values.toolVariants?.[id])}}/>
}
export function Reorder({value,change,renderChoice}){
 const {values,set,t,say,api,accent}=useHub()
 const list=useRef(),drag=useRef(),ghost=useRef(),before=useRef(new Map())
 const [held,hold]=useState(null)
 const positions=()=>Array.from(list.current.children,el=>el.getBoundingClientRect())
 useLayoutEffect(()=>{
  const motions=[]
  for(const node of list.current.children){
   const box=node.getBoundingClientRect(),prev=before.current.get(node.dataset.item)
   if(prev&&values.motion&&!matchMedia('(prefers-reduced-motion: reduce)').matches){
    const dx=prev.left-box.left,dy=prev.top-box.top
    if(dx||dy)motions.push(node.animate([{transform:`translate(${dx}px,${dy}px)`},{transform:'none'}],{duration:220,easing:'cubic-bezier(.22,1.4,.42,1)'}))
   }
  }
  before.current.clear()
  return ()=>motions.forEach(motion=>motion.cancel())
 },[held?.index,value])
 function remember(){
  before.current=new Map(Array.from(list.current.children,n=>[n.dataset.item,n.getBoundingClientRect()]))
 }
 function start(e,id,index){
  if(e.button!==0||drag.current)return
  // Moving a keyed slot can detach its button and lose pointer capture.
  list.current.setPointerCapture(e.pointerId)
  drag.current={id,index,pointer:e.pointerId,slots:positions(),x:e.clientX,y:e.clientY,moved:false}
 }
 function move(e){
  const d=drag.current
  if(!d||d.pointer!==e.pointerId)return
  if(!d.moved&&Math.hypot(e.clientX-d.x,e.clientY-d.y)<4)return
  let best=Infinity,index=0
  d.slots.forEach((r,i)=>{
   const distance=Math.hypot(e.clientX-r.x-r.width/2,e.clientY-r.y-r.height/2)
   if(distance<best){index=i;best=distance}
  })
  if(!d.moved||index!==d.index){
   if(index!==d.index)remember()
   d.moved=true
   d.index=index
   hold({id:d.id,index,x:e.clientX,y:e.clientY})
  }
  if(ghost.current)ghost.current.style.translate=`${e.clientX}px ${e.clientY}px`
 }
 function shift(id,index){
  const next=value.filter(n=>n!==id)
  next.splice(Math.max(0,Math.min(index,next.length)),0,id)
  return next
 }
 function end(e){
  const d=drag.current
  if(!d||d.pointer!==e.pointerId)return
  before.current.clear()
  drag.current=null
  hold(null)
  if(e.type==='pointerup'&&d.moved&&value[d.index]!==d.id)change(shift(d.id,d.index))
 }
 useLayoutEffect(()=>{
  const cancel=e=>{
   const d=drag.current
   if(!d)return
   if(e.type==='keydown'){
    if(e.key!=='Escape')return
    e.preventDefault()
    e.stopPropagation()
   }
   before.current.clear()
   drag.current=null
   hold(null)
   if(list.current.hasPointerCapture(d.pointer))list.current.releasePointerCapture(d.pointer)
  }
  window.addEventListener('blur',cancel)
  window.addEventListener('keydown',cancel,true)
  return ()=>{
   window.removeEventListener('blur',cancel)
   window.removeEventListener('keydown',cancel,true)
  }
 },[])
 const preview=held?shift(held.id,held.index):value
 return <div className="orderstrip" ref={list} onPointerMove={move} onPointerUp={end}
  onPointerCancel={end} onLostPointerCapture={end}>{preview.map((id,i)=>{
  const hidden=values.invisible.includes(id),name=t(api.toolName(id,values.toolVariants?.[id]))
  return <div key={id} data-item={id} className={`slot ${hidden?'is-off':''} ${held?.id===id?'insert-at':''}`}>
   <button className="handle" title={name} aria-label={name} onPointerDown={e=>start(e,id,i)}
    onKeyDown={e=>{if(!['ArrowLeft','ArrowRight'].includes(e.key))return;e.preventDefault();remember();change(shift(id,i+(e.key==='ArrowLeft'?-1:1)))}}><ToolGlyph id={id}/></button>
   <button aria-label={t(hidden?'显示':'隐藏')+name} title={t(hidden?'显示':'隐藏')+' · '+name} onClick={()=>{
    if(!hidden&&values.invisible.length===value.length-1)return say(t('至少保留一个标注工具'))
    set('invisible',hidden?values.invisible.filter(x=>x!==id):[...values.invisible,id])
   }}><I name={hidden?'EyeOff':'Eye'} size={14}/></button>
   {renderChoice?.(id)}
  </div>
 })}{held&&createPortal(<div ref={ghost} className="held-icon" style={{left:0,top:0,translate:`${held.x}px ${held.y}px`,'--signal':accent,'--icon-accent':accent}}><ToolGlyph id={held.id}/></div>,document.body)}</div>
}
