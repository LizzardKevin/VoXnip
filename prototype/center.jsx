import React,{useState,useEffect,useLayoutEffect,useRef,useMemo} from 'react'
import {catalog,rows,themes,themeKeywords,packages,lightInk} from './catalog'
import {languages,localeOf,tr} from './locale'
import {Store,statusName} from './extensions'
import {resetFolder} from './folder'
import {GlassCard} from './vendor/liquid-glass/glass-card'
import {I,Diagram,Control,Context} from './settings'

const materials=['auto','glass','solid']
const materialLabels=['自动','液态玻璃','纯色']
const scheme=matchMedia('(prefers-color-scheme: light)')
const disabledBy={
 aiModel:['local',true],authorize:['local',true],audioQuality:['originalAudio',false],
 noticeCopy:['autoCopy',false],retention:['history',false],historyCount:['history',false],
 pasteContent:['autoPaste',false],quality:['format','PNG'],
 copyQR:['qr',false],
}
const messages={
 'license':['开源组件与许可','Liquid Glass UI · Bilal Abdullah Gürşen，MIT。React 与 React DOM 使用 MIT 许可，UI SDK 使用 Apache 2.0，Lucide 图标使用 ISC 许可。完整许可随本地文件提供。'],
 'policy':['隐私说明','本原型使用本地图片。语音、系统权限、应用安装和云端操作只演示设置流程。麦克风仅在你点击测试时使用，回放完成后释放录音。不上传图片和文字。'],
 'models':['模型管理','语音与文字模型在正式版中按需加载。此页仅预览本地模型选择，不下载任何文件。'],
 'feedback':['意见反馈','可复制反馈模板，填写希望改进的地方。不会自动发送。'],
 'import':['导入原型设置','选择从本原型导出的 JSON 文件。导入仅影响当前页面。'],
 'resetAll':['恢复全部默认设置','所有分类的设置将恢复默认值，保留当前截图和标注。'],
 'reset':['恢复当前分类','本页的设置将恢复默认值，其他分类保持不变。']
}
function readConfig(parsed,defaults){
 if(!parsed||typeof parsed!=='object'||Array.isArray(parsed))throw Error()
 const next=structuredClone(defaults)
 for(const k of Object.keys(next)){
  const v=parsed[k],spec=rows.find(r=>r.id===k)
  if(v===undefined)continue
  if(typeof v!==typeof next[k] ||v==null)throw Error()
  if(spec?.kind==='range'&&(v<spec.opts[0]||v>spec.opts[1]))throw Error()
  if(['pick','menu'].includes(spec?.kind)&&!spec.opts.includes(v))throw Error()
  if(k==='brand'&&!Object.hasOwn(themes,v))throw Error()
  if(k==='language'&&!Object.hasOwn(languages,v))throw Error()
  if(k==='font'&&!/^[ \p{L}\p{N}_.-]+$/u.test(v))throw Error()
  if(k==='ink'&&(!Number.isInteger(v)||v<0||v>=6))throw Error()
  if(k==='plugins'&&(Array.isArray(v)||Object.entries(v).some(([name,x])=>!packages.some(p=>p.id===name)||!['none','on','off','saved'].includes(x))))throw Error()
  if(k==='pens'){
   if(!Array.isArray(v)||v.length!==6||v.some((c,i)=>!(i===0&&c===null)&&!/^#[a-f\d]{6}$/i.test(c)))throw Error()
   next[k]=v;continue
  }
  if(typeof v==='string'&&v.length>(k==='folder'?260:50))throw Error()
  if(Array.isArray(next[k])){
   if(!Array.isArray(v)||v.length>(k==='words'?5000:150)||v.some(x=>typeof x!=='string'||x.length>100))throw Error()
   if(k==='additional'&&(v.length>2||new Set([parsed.shortcut??defaults.shortcut,...v]).size!==1+v.length))throw Error()
   if((k==='invisible'||k==='order')&&v.some(id=>!defaults.order.includes(id)))throw Error()
   if(k==='order'&&(new Set(v).size!==defaults.order.length||v.length!==defaults.order.length))throw Error()
  }
  if(k==='toolkeys'&&(Object.keys(v).length!==Object.keys(defaults.toolkeys).length||Object.keys(defaults.toolkeys).some(id=>typeof v[id]!=='string'||!(/^[A-Z]$/.test(v[id])))))throw Error()
  next[k]=v
 }
 return next
}
function Modal({type,close,confirm,defaults,report,t}){
 const [title,desc]=messages[type]
 const [error,fail]=useState('')
 const feedback=useRef(null)
 return <div className="hubModal" onClick={e=>{if(e.target===e.currentTarget)close()}}><div role="alertdialog" aria-label={t(title)}>
  <h3>{t(title)}</h3><p>{t(desc)}</p>
  {type==='feedback'&&<textarea ref={feedback} aria-label={t('反馈内容')} defaultValue={t('使用的功能：\n遇到的情况：\n希望如何调整：')}/>}
  {type==='import'&&<input type="file" accept=".json" onChange={async e=>{
   try{const f=e.target.files[0];if(!f||f.size>100000)throw Error()
    confirm(readConfig(JSON.parse(await f.text()),defaults))
   }catch{fail('文件不符合原型设置格式，请重新选择。')}
  }}/>}
  {error&&<p role="alert">{t(error)}</p>}
  <div className="modal-actions"><button autoFocus className="quiet" onClick={close}>{t(type.startsWith('reset')?'取消':'关闭')}</button>
   {type==='feedback'&&<button className="primary" onClick={async()=>{try{await navigator.clipboard.writeText(feedback.current.value);close();report('反馈已复制')}catch{fail('可手动选择文字复制')}}}>{t('复制反馈')}</button>}
   {type.startsWith('reset')&&<button className="primary" onClick={()=>confirm()}>{t('确认恢复')}</button>}
  </div>
 </div></div>
}
function Surface({theme,glass,children,fallback}){
 const options=useMemo(()=>({
  tintColor:theme==='dark'?'#11171f':'#f6f8fa',borderAlpha:.45,borderColor:'#ffffff',
  refraction:.68,light:.16,bendCurve:16,saturation:1.24,shadow:0
 }),[theme])
 const box=useRef(null)
 useEffect(()=>{
  if(!glass)return
  let off=false
  const timeout=setTimeout(()=>{
   if(!off&&!document.hidden&&!box.current?.querySelector('[data-glass-ready]'))fallback()
  },3500)
  return ()=>{off=true;clearTimeout(timeout)}
 },[glass,theme])
 return <div className="window-shell" ref={box} data-theme={theme}>
 {glass&&<GlassCard key={theme} aria-hidden tint={theme==='dark'?.57:.76} blur={15} optics={options} className="window-body rounded-[27px]"/>}
 <div data-glass-skip="" className={'window-content'+(glass?'':' solid')}>{children}</div>
 </div>
}
export function Center({api,defaults,model,store}){
 const [page,navigate]=useState(api.startPage||0),[query,search]=useState(''),[record,setRecord]=useState(null)
 const [values,update]=useState({...model}),[modal,dialog]=useState(null),[note,notify]=useState('')
 const [light,systemLight]=useState(scheme.matches)
 const timer=useRef(),scroll=useRef(),host=useRef(),field=useRef()
 const [detail,setDetail]=useState(api.startDetail||''),[filter,changeFilter]=useState('all')
 const [langTag,langChanged]=useState(navigator.language)
 const code=localeOf(values.language,langTag)
 const t=s=>tr(s,code)
 const theme=values.theme==='跟随系统'?(light?'light':'dark'):values.theme==='浅色'?'light':'dark'
 const glass=api.glass
 const accent=themes[values.brand]
 const [iconInk,labelInk]=theme==='light'?lightInk[values.brand]:[accent,accent]
 const tab=catalog[page]
 const term=query.trim().toLowerCase()
 const isStore=tab.name==='插件'&&!term
 const selected=packages.find(p=>p.id===detail)
 const indexed=catalog.map(cat=>cat.name==='插件'?{...cat,groups:packages.map(p=>({title:p.name,rows:[{id:p.id+'Link',kind:'pluginLink',label:p.name,opts:p.groups.flatMap(g=>g.rows.map(r=>r.label)),icon:p.icon,hint:p.desc}]}))}:cat)
 const sections=term?indexed.flatMap(cat=>cat.groups.map(g=>({
  title:t(cat.name)+' / '+t(g.title),rows:g.rows.filter(r=>
   [cat.name,g.title,r.label,r.hint,...r.opts,...(r.kind==='themes'?themeKeywords:[])].flatMap(s=>[s,t(s)]).join(' ').toLowerCase().includes(term))
 })).filter(g=>g.rows.length)):tab.groups
 function say(s){
  clearTimeout(timer.current);notify(t(s));timer.current=setTimeout(()=>notify(''),2600)
 }
 function patch(delta){
  if(delta.language)notify('')
  if(delta.local===true)delta.aiModel='本地模型'
  Object.assign(model,delta)
  update({...model})
  api.apply(model,delta)
  if(delta.material)api.choose(materials[materialLabels.indexOf(delta.material)])
 }
 const set=(id,v)=>patch({[id]:v})
 function reset(data){
  if(data||modal==='resetAll'||tab.groups.some(g=>g.rows.some(r=>r.id==='folder')))resetFolder()
  let next=data||structuredClone(defaults)
  if(modal==='reset'){
   next={...values}
   for(const r of tab.groups.flatMap(g=>g.rows))if(r.id in defaults)next[r.id]=structuredClone(defaults[r.id])
   if(page===3){next.invisible=[];next.ink=0}
  }
  Object.assign(model,next);update({...model});dialog(null);setRecord(null)
  api.replace(next);api.choose(materials[materialLabels.indexOf(next.material)])
  say(data?'设置已导入':'已恢复默认设置')
 }
 function go(i){navigate(i);search('');setRecord(null);setDetail('');changeFilter('all')}
 function pluginPage(id){navigate(catalog.findIndex(c=>c.name==='插件'));setDetail(id);search('');setRecord(null)}
 useEffect(()=>{document.documentElement.lang=code;document.title=t('截语 · 设置中心')},[code])
 useEffect(()=>{const fn=()=>langChanged(navigator.language);window.addEventListener('languagechange',fn);return ()=>window.removeEventListener('languagechange',fn)},[])
 useLayoutEffect(()=>{if(scroll.current)scroll.current.scrollTop=0},[page,query,detail])
 useEffect(()=>{
  function themeChanged(){systemLight(scheme.matches)}
  scheme.addEventListener('change',themeChanged)
  host.current?.focus({preventScroll:true})
  return ()=>{clearTimeout(timer.current);scheme.removeEventListener('change',themeChanged)}
 },[])
 useEffect(()=>{
  if(!glass||api.material!=='auto')return
  let raf=0,failures=0
  function measure(){
   if(raf||document.hidden)return
   raf=requestAnimationFrame(()=>{
    const start=performance.now()
    raf=requestAnimationFrame(()=>{
     raf=0
     if(document.hidden)return
     failures=performance.now()-start>55?failures+1:0
     if(failures>=3)api.fallback()
    })
   })
  }
  const el=host.current
  el.addEventListener('pointerup',measure)
  el.addEventListener('scroll',measure,true)
  return ()=>{cancelAnimationFrame(raf);el.removeEventListener('pointerup',measure);el.removeEventListener('scroll',measure,true)}
 },[glass,api.material,theme])
 function handleKey(e){
  e.stopPropagation()
  if(e.key==='Escape'){
   e.preventDefault()
   if(modal)dialog(null)
   else if(query)search('')
   else if(detail)setDetail('')
   else api.close()
  }
  if((e.ctrlKey||e.metaKey)&&e.key==='f'){e.preventDefault();field.current?.focus()}
  if(e.key==='Tab'){
   const root=host.current.querySelector('.hubModal')||host.current
   const list=Array.from(root.querySelectorAll('button:not(:disabled),input:not(:disabled),textarea,select:not(:disabled)')).filter(n=>n.tabIndex>=0&&n.getClientRects().length)
   if(!list.length)return
   const end=e.shiftKey?list[0]:list.at(-1)
   if(document.activeElement===end||!list.includes(document.activeElement)){e.preventDefault();(e.shiftKey?list.at(-1):list[0]).focus()}
  }
 }
 const ctx={values,set,patch,say,dialog,record,setRecord,theme,glass,accent,pluginPage,api,defaults,code,t}
 const groups=items=>items.map(g=><section key={t(g.title)} className="hub-section"><h2>{t(g.title)}</h2>
       {g.rows.map(r=>{
        const dep=disabledBy[r.id],disabled=dep&&values[dep[0]]===dep[1]
        const hint=r.id==='material'?(values.material==='自动'?t('自动')+' · '+t(glass?'液态玻璃':'纯色'):(values.material==='液态玻璃'&&!glass?'当前设备或系统设置要求使用纯色':'即刻应用到设置中心和截图工具栏')):r.hint
        const info=r.kind==='pluginLink'?t(statusName(values.plugins[r.id.replace('Link','')])):t(hint)
        return <div key={r.id} data-row={r.id} className={'hub-row '+(['toolkeys','order','words'].includes(r.kind)?'wide-row':'')+(disabled?' muted-row':'')}>
          <Diagram name={r.icon}/>
          <div className="row-name">{r.kind==='folder'?<label htmlFor="choose-output-dir">{t(r.label)}</label>:t(r.label)}{info&&<small>{info}</small>}</div>
          <div className="row-control" inert={disabled||undefined}><Control r={r}/></div>
        </div>})}</section>)
 return <Context.Provider value={ctx}><Surface {...{theme,glass}} fallback={api.fallback}>
  <div className="settings-layout" data-size={values.size} data-motion={values.motion} ref={host} tabIndex={-1} onKeyDown={handleKey}
   style={{'--lime':accent,'--signal':labelInk,'--icon-accent':iconInk}}>
   <svg width="0" height="0" aria-hidden="true" style={{position:'absolute'}}><defs>
    <linearGradient id="icon-split" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="24" y2="24"><stop offset={theme==="light"?"50%":"55%"} stopColor="var(--ink-icon)"/><stop offset={theme==="light"?"50%":"55%"} stopColor="var(--icon-accent)"/></linearGradient>
   </defs></svg>
   <div className="side-rail">
    <div className="hub-name"><span className="symbol" dangerouslySetInnerHTML={{__html:api.logo}}/></div>
    <label className="hub-search"><I name="Search" size={17}/><input ref={field} value={query} onChange={e=>{setRecord(null);search(e.target.value)}} placeholder={t("搜索设置")} aria-label={t("搜索设置")}/>
     {query?<button aria-label={t("清空搜索")} onClick={()=>{search('');field.current.focus()}}><I name="X" size={16}/></button>:<kbd>Ctrl F</kbd>}
    </label>
    <nav aria-label={t("设置分类")}>{catalog.map((cat,i)=>
      <button key={cat.name} data-page={cat.name} aria-current={i===page&&!term?'page':undefined} onClick={()=>go(i)}>
       <I name={cat.icon}/>{t(cat.name)}
      </button>)}</nav>
   </div>
   <div className="hub-content">
    <div className="hub-title">{isStore&&selected&&<button className="back" aria-label={t('返回插件')} onClick={()=>pluginPage('')}><I name="ArrowLeft"/></button>}<h1>{t(term?'搜索结果':isStore&&selected?selected.name:tab.name)}</h1>
     {!term&&!isStore&&page!==8&&<button className="reset-page" aria-label={t("恢复本页默认设置")} onClick={()=>dialog('reset')}><I name="RotateCcw" size={16}/><span>{t('恢复默认')}</span></button>}
     <button aria-label={t("关闭设置")} data-center-close onClick={api.close}><I name="X" size={21}/></button>
    </div>
    <div ref={scroll} className="hub-scroll">
     {sections.length===0&&<div className="no-hits"><I name="Search" size={30}/>{t('没有找到匹配项')}<button className="quiet" onClick={()=>search('')}>{t('返回全部设置')}</button></div>}
     {isStore?<Store key={detail} detail={detail} groups={groups} filter={filter} changeFilter={changeFilter}/>:groups(sections)}
    </div>
    <div className="hub-foot"><span><I name="Info" size={15}/>{t('原型预览，仅在本页生效')}</span><button className="primary" onClick={api.close}>{t('完成')}</button></div>
   </div>
   {note&&<div className="hub-alert" role="status">{note}</div>}
   {modal&&<Modal t={t} type={modal} close={()=>dialog(null)} confirm={reset} defaults={defaults} report={say}/>}
  </div>
 </Surface></Context.Provider>
}
