import React,{useState,useContext,createContext} from 'react'
import {createRoot} from 'react-dom/client'
import {Center} from './center'
import {Switch} from './vendor/liquid-glass/controls/Switch'
import {RangeSlider} from './vendor/liquid-glass/controls/RangeSlider'
import {getGlassRuntime} from './vendor/liquid-glass/controls/glass/runtime'
import {initial,rows,themes,colorsOf} from './catalog'
import {Dictionary,Fonts,Microphone} from './inputs'
import {ToolGlyph,Themes,Pens,Reorder} from './customize'
import {PluginLink} from './extensions'
import {Folder} from './folder'
export {selectedFolder,saveInFolder} from './folder'
import {languages,tr,localeOf} from './locale'

export const Context=createContext(null)
export const useHub=()=>useContext(Context)
export {languages,tr,localeOf}
export function canvasConfig(v){
 const swatches=colorsOf(v)
 return {...v,accentC:themes[v.brand],color:swatches[v.ink],swatches}
}
export function baseline(){return {...structuredClone(initial),plugins:{}}}
const toolsList={move:'选择',rect:'矩形',ellipse:'椭圆',arrow:'箭头',pen:'画笔',high:'荧光笔',text:'文字',count:'序号',blur:'马赛克',erase:'橡皮擦',voice:'语音'}
const keyboardRows=rows.filter(r=>r.kind==='key')
const normalKeys=['Ctrl + C','Ctrl + S','Ctrl + Z','Ctrl + Y','Ctrl + O','Win + Shift + S','Print Screen']
let root,view,model,initialState
export async function show(host,api){
 view=api
 if(!model){
  initialState=baseline()
  model=structuredClone(initialState)
  api.replace(model)
 }
 // Mount all three upstream components together, or use native HTML controls
 // from the start. The library initializes its shared GPU runtime asynchronously.
 if(api.glass){
  try{await getGlassRuntime()}catch{if(view===api)api.fallback();return}
  if(view!==api)return
 }
 root??=createRoot(host)
 model.material={auto:'自动',glass:'液态玻璃',solid:'纯色'}[api.material]
 root.render(<Center api={api} model={model} defaults={initialState} store={v=>model=v}/>)
}
export function hide(){root?.unmount();root=null;view=null}
export function I({name,size=19}){
 const icon=useHub()?.icon??view.icon
 return <span className="glyph" aria-hidden="true" dangerouslySetInnerHTML={{__html:icon(name,size)}}/>
}
const diagrams={
 start:<><rect x="5" y="6" width="46" height="31" rx="5"/><path d="M21 42h14m-7-5v5M6 14h44" /><path className="lit" d="M22 19l13 6-6 2-2 6z"/></>,
 tray:<><rect x="3" y="7" width="50" height="30" rx="5"/><path d="M4 27h48m-41 5h8m4 0h3"/><path className="lit" d="M36 21l4-4 4 4m-4 8v-9"/><circle className="lit" cx="40" cy="32" r="1.6"/></>,
 theme:<><circle cx="20" cy="23" r="13"/><path d="M20 10v26a13 13 0 0 0 0-26" fill="currentColor"/><circle className="lit" cx="36" cy="23" r="13" fillOpacity=".48"/></>,
 glass:<><rect x="6" y="6" width="34" height="26" rx="6" transform="rotate(-8 23 19)"/><rect className="lit" x="16" y="15" width="34" height="25" rx="7" fillOpacity=".3"/><path className="lit" d="M23 32l8-9m0 9 4-5"/></>,
 crop:<><rect x="6" y="9" width="44" height="28" rx="3" strokeDasharray="3 3"/>{[[6,9],[50,9],[6,37],[50,37]].map(([x,y])=><rect key={x+'-'+y} x={x-2} y={y-2} width="4" height="4" className="lit"/>)}<path d="M15 31l9-11 7 7 5-4 7 8"/></>,
 pass:<><rect x="5" y="5" width="31" height="23" rx="4"/><rect x="20" y="16" width="31" height="23" rx="4"/><path className="lit" d="M15 14l22 8-9 4-4 10z"/></>,
 arrow:<path className="lit" d="M6 34Q24 4 45 18m-6-10 8 11-14 2" strokeWidth="3.5"/>,
 paste:<><rect x="8" y="6" width="25" height="30" rx="4"/><path d="M14 15h12M14 21h7"/><rect className="lit" x="22" y="19" width="27" height="22" rx="4" fillOpacity=".3"/><path className="lit" d="M28 35l6-7 4 5 2-2 4 4"/></>,
 wave:<>{[6,16,30,15,22,35,15,6].map((n,i)=><path className={i>1&&i<6?'lit':''} key={i} d={`M${7+i*6} ${22-n/2}v${n}`} strokeWidth="3.5"/>)}</>
}
export function Diagram({name}){
 return <span className="diagram">{diagrams[name]?<svg viewBox="0 0 56 46" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round">{diagrams[name]}</svg>:<I name={name} size={23}/>}</span>
}
export function Toggle({label,value,change}){
 const {glass,theme,accent}=useHub()
 if(glass)return <div className="kit-switch"><Switch theme={theme} size="sm" color={accent} label={label} labelSide="left" checked={value} onChange={change}/></div>
 return <button aria-label={label} className="flat-switch" role="switch" aria-checked={value} onClick={()=>change(!value)}><i/></button>
}
export function Slider({r,value,change}){
 const {theme,glass,accent,t}=useHub()
 const [min,max,unit]=r.opts
 return <div className="range-control">
 {glass?<div className="kit-range"><RangeSlider theme={theme} color={accent} min={min} max={max} size="sm" label={r.label} showValue={false} value={value} onChange={change}/></div>
  :<input type="range" aria-label={r.label} min={min} max={max} value={value} onChange={e=>change(+e.target.value)}/>}
 <output>{value}{t(unit)}</output></div>
}
function Shortcut({id,label,value,change}){
 const {record,setRecord,values,say,t}=useHub()
 const listening=record===id
 const detect=e=>{
  if(!listening||e.key==='Tab')return
  e.stopPropagation();e.preventDefault()
  if(e.key==='Escape')return setRecord(null)
  if(['Control','Alt','Shift','Meta'].includes(e.key))return
  const v=view.hotkey(e)
  const keys=[...keyboardRows.map(k=>[k.id,k.label,values[k.id]]),...values.additional.map((v,i)=>['add'+i,'附加截图键',v]),...Object.entries(values.toolkeys).map(([k,v])=>['tool'+k,toolsList[k],v])]
  const duplicate=keys.find(([k,,val])=>k!==id&&val===v)
  if(duplicate||normalKeys.includes(v))return say(t('已用于「{name}」，请换一个组合').replace('{name}',t(duplicate?.[1]||'系统或画布操作')))
  if(id.startsWith('tool')?!/^[A-Z]$/.test(v):!(/^(F([2-9]|1[0-2]))$/.test(v)||e.altKey||e.ctrlKey||e.metaKey))
   return say(t(id.startsWith('tool')?'请输入单个英文字母':'请使用组合键或 F2 至 F12'))
  change(v);setRecord(null);say(t('本页快捷键已更新'))
 }
 return <button className={'captureKey '+(listening?'keyActive':'')} title={t(label)} aria-label={t('修改')+t(label)} data-hot={id} onBlur={()=>{if(listening)setRecord(null)}} onClick={e=>{e.currentTarget.focus();setRecord(id)}} onKeyDown={detect}>
 {listening?t('请按下新快捷键'):<>{value.split(' + ').map((v,i)=><React.Fragment key={i}>{i>0&&<small>+</small>}<kbd>{t(v)}</kbd></React.Fragment>)}{!id.startsWith('tool')&&<I name="SquarePen" size={15}/>}</>}</button>
}
export function Control({r}){
 const {values,set,dialog,t}=useHub()
 const {kind,id,opts}=r,label=t(r.label),value=values[id],change=v=>set(id,v)
 switch(kind){
 case 'switch':return <Toggle {...{label,value,change}}/>
 case 'range':return <Slider r={{...r,label}} value={value} change={change}/>
 case 'pick':return <div className="segment" role="group" aria-label={label}>{opts.map((o,i)=><button key={o} aria-pressed={value===o} onClick={()=>change(o)}>{id==='theme'&&<I name={['Monitor','Sun','Moon'][i]} size={15}/>}{t(o)}</button>)}</div>
 case 'themes':return <Themes {...{value,change}}/>
 case 'pens':return <Pens/>
 case 'order':return <Reorder {...{value,change}}/>
 case 'mic':return <Microphone/>
 case 'font':return <Fonts {...{value,change}}/>
 case 'words':return <Dictionary {...{value,change}}/>
 case 'pluginLink':return <PluginLink id={id.replace('Link','')}/>
 case 'language':return <div className="menu-select"><select aria-label={label} value={value} onChange={e=>change(e.target.value)}>{Object.entries(languages).map(([k,v])=><option key={k} value={k}>{k==='auto'?t(v)+' · '+languages[localeOf('auto')]:v}</option>)}</select><I name="ChevronDown" size={16}/></div>
 case 'menu':return <div className="menu-select"><select aria-label={label} value={value} onChange={e=>change(e.target.value)}>{opts.map(o=><option key={o} value={o}>{t(o)}</option>)}</select><I name="ChevronDown" size={16}/></div>
 case 'text':return <input className="short-input" aria-label={label} maxLength={28} value={value} onChange={e=>change(e.target.value)}/>
 case 'key':return <Shortcut {...{id,label,value,change}}/>
 case 'name':return <span className="subvalue">{view.filename()}</span>
 case 'agent':return <a download={id==='agent2'?'read-motion-photo.zip':'VoXnip-Project-Skills.zip'} className="quiet pack-link" href={'data:application/zip;base64,'+view.packs[id==='agent2'?1:0]}><I name="Download" size={16}/>{t('下载技能包')}</a>
 case 'folder':return <Folder {...{label,value,change}}/>
 case 'version':return <span className="subvalue">M1 · {t('交互原型')}</span>
 case 'diagnosis':return <span className="subvalue">{view.glass?t('液态玻璃')+' · WebGL 2':t('纯色')} · {innerWidth} × {innerHeight}</span>
 case 'config':return <div className="chips">
 <button onClick={()=>dialog('import')}>{t('导入')}</button>
 <button onClick={()=>{const link=document.createElement('a');link.href=URL.createObjectURL(new Blob([JSON.stringify(values,null,2)],{type:'application/json'}));link.download='VoXnip.json';link.click();setTimeout(()=>URL.revokeObjectURL(link.href),3000)}}>{t('导出')}</button></div>
 case 'toolkeys':return <div className="toolkeys">{Object.entries(value).map(([key,v])=><div title={t(toolsList[key])} key={key}><ToolGlyph id={key}/><Shortcut id={'tool'+key} label={toolsList[key]} value={v} change={next=>change({...value,[key]:next})}/></div>)}</div>
 case 'additional':return <div className="chips" data-extras>{value.map((v,i)=><div className="tag" key={i}><Shortcut id={'add'+i} label={t('附加截图键')+(i+1)} value={v} change={next=>change(value.map((x,j)=>j===i?next:x))}/><button aria-label={t('移除快捷键')} onClick={()=>change(value.filter((_,j)=>j!==i))}><I name="X" size={14}/></button></div>)}
 {value.length<2&&<button className="extra-key" onClick={()=>{change([...value,'点击录入']);requestAnimationFrame(()=>document.querySelector('[data-hot=add'+value.length+']')?.click())}}><I name="Plus" size={15}/>{t('添加')}</button>}</div>
 default:return <button className="quiet" onClick={()=>dialog(kind)}>{t(({resetAll:'恢复默认',license:'查看许可',policy:'查看说明',feedback:'整理反馈'})[kind])}<I name="ChevronRight" size={15}/></button>
 }
}
