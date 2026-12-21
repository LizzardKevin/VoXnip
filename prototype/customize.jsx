import React,{useRef,useState,useLayoutEffect} from 'react'
import {createPortal} from 'react-dom'
import {themes,colorsOf,lightInk} from './catalog'
import {I,useHub} from './settings'

import openai from '@lobehub/icons-static-svg/icons/openai.svg'
import claude from '@lobehub/icons-static-svg/icons/claude.svg'
import gemini from '@lobehub/icons-static-svg/icons/gemini.svg'
import github from '@lobehub/icons-static-svg/icons/github.svg'
import workbuddy from './vendor/marks/workbuddy.svg'
import wechat from './vendor/marks/wechat.svg'

const marks={ChatGPT:openai,Claude:claude,Gemini:gemini,WorkBuddy:workbuddy,GitHub:github,WeChat:wechat}
function Mark({name}){
 return <i aria-hidden="true" className="brand-mark" dangerouslySetInnerHTML={{__html:marks[name]}}/>
}
export function Themes({value,change}){
 return <div className="themes">{Object.entries(themes).map(([name,color])=><button key={name} aria-pressed={value===name} title={name} style={{'--brand':color,'--mark':lightInk[name][0]}} onClick={()=>change(name)}><Mark name={name}/><span>{name}</span></button>)}</div>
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
 const {api}=useHub()
 return <span aria-hidden="true" className="tool-glyph" dangerouslySetInnerHTML={{__html:api.toolIcon(id)}}/>
}
export function Reorder({value,change}){
 const {values,set,t,say,api,accent}=useHub()
 const list=useRef(),drag=useRef(),before=useRef(new Map())
 const [held,hold]=useState(null)
 const positions=()=>Array.from(list.current.children,el=>el.getBoundingClientRect())
 useLayoutEffect(()=>{
  for(const node of list.current.children){
   const box=node.getBoundingClientRect(),prev=before.current.get(node.dataset.item)
   if(prev&&values.motion&&!matchMedia('(prefers-reduced-motion: reduce)').matches){
    const dx=prev.left-box.left,dy=prev.top-box.top
    if(dx||dy)node.animate([{transform:`translate(${dx}px,${dy}px)`},{transform:'none'}],{duration:220,easing:'cubic-bezier(.22,1.4,.42,1)'})
   }
  }
  before.current.clear()
 },[held?.index,value])
 function remember(){
  before.current=new Map(Array.from(list.current.children,n=>[n.dataset.item,n.getBoundingClientRect()]))
 }
 function start(e,id,index){
  if(e.button!==0)return
  e.currentTarget.setPointerCapture(e.pointerId)
  drag.current={id,index,slots:positions(),x:e.clientX,y:e.clientY}
 }
 function move(e){
  const d=drag.current
  if(!d||(!held&&Math.hypot(e.clientX-d.x,e.clientY-d.y)<4))return
  let best=Infinity,index=0
  d.slots.forEach((r,i)=>{
   const distance=Math.hypot(e.clientX-r.x-r.width/2,e.clientY-r.y-r.height/2)
   if(distance<best){index=i;best=distance}
  })
  if(index!==d.index){remember();d.index=index}
  hold({id:d.id,index,x:e.clientX,y:e.clientY})
 }
 function shift(id,index){
  const next=value.filter(n=>n!==id)
  next.splice(Math.max(0,Math.min(index,next.length)),0,id)
  return next
 }
 function end(){
  if(held&&drag.current){remember();change(shift(held.id,drag.current.index))}
  hold(null);drag.current=null
 }
 const preview=held?shift(held.id,held.index):value
 return <div className="orderstrip" ref={list}>{preview.map((id,i)=>{
  const hidden=values.invisible.includes(id),name=t(api.toolName(id))
  return <div key={id} data-item={id} className={`slot ${hidden?'is-off':''} ${held?.id===id?'insert-at':''}`}>
   <button className="handle" title={name} aria-label={name} onPointerDown={e=>start(e,id,i)} onPointerMove={move} onPointerUp={end} onPointerCancel={()=>{hold(null);drag.current=null}}
    onKeyDown={e=>{if(!['ArrowLeft','ArrowRight'].includes(e.key))return;e.preventDefault();remember();change(shift(id,i+(e.key==='ArrowLeft'?-1:1)))}}><ToolGlyph id={id}/></button>
   <button aria-label={t(hidden?'显示':'隐藏')+name} title={t(hidden?'显示':'隐藏')+' · '+name} onClick={()=>{
    if(!hidden&&values.invisible.length===value.length-1)return say(t('至少保留一个标注工具'))
    set('invisible',hidden?values.invisible.filter(x=>x!==id):[...values.invisible,id])
   }}><I name={hidden?'EyeOff':'Eye'} size={14}/></button>
  </div>
 })}{held&&createPortal(<div className="held-icon" style={{left:held.x,top:held.y,'--signal':accent}}><ToolGlyph id={held.id}/></div>,document.body)}</div>
}
