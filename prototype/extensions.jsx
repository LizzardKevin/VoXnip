import React,{useEffect,useState,useRef} from 'react'
import {I,Diagram,Toggle,useHub} from './settings'
import {packages} from './catalog'
const installed=s=>s==='on'||s==='off'
export const statusName=s=>({on:'已启用',off:'已停用',saved:'已保留设置'}[s]||'未安装')
export function PluginLink({id}){
 const {values,pluginPage,t}=useHub()
 const status=values.plugins[id]
 return <button className="quiet install-link" data-plugin-link={id} onClick={()=>pluginPage(id)}>
  <I name={installed(status)?'Settings':'Download'} size={15}/>{t(installed(status)?'设置':'去安装')}<I name="ChevronRight" size={15}/>
 </button>
}
export function Store({detail,groups,filter,changeFilter}){
 const {values,patch,pluginPage,say,t,defaults}=useHub()
 const [ask,prompt]=useState(null)
 const [percent,setPercent]=useState(-1)
 const [purge,mark]=useState(false)
 const active=packages.find(p=>p.id===detail)
 const status=id=>values.plugins[id]
 const change=(id,v,extras={})=>patch({...extras,plugins:{...values.plugins,[id]:v}})
 function cancel(){setPercent(-1);prompt(null);mark(false)}
 useEffect(()=>{
  if(percent<0||!ask)return
  if(percent>=100){
   change(ask.id,'on');cancel();changeFilter('all');pluginPage(ask.id);say(t('安装完成'))
   return
  }
  const handle=setTimeout(()=>setPercent(n=>n+5),88)
  return ()=>clearTimeout(handle)
 },[percent,ask])
 useEffect(()=>{
  if(!ask)return
  const close=e=>{if(e.key==='Escape'){e.preventDefault();e.stopPropagation();cancel()}}
  window.addEventListener('keydown',close,true)
  return ()=>window.removeEventListener('keydown',close,true)
 },[ask])
 function remove(){
  const clean=purge||ask.mode==='clear'
  const extras={}
  if(clean)for(const g of ask.groups)for(const item of g.rows)if(item.id in defaults)extras[item.id]=structuredClone(defaults[item.id])
  change(ask.id,clean?'none':'saved',extras)
  cancel();changeFilter('all');pluginPage('');say(t(clean?'已删除插件数据':'已保留设置'))
 }
 function actions(p){
  const state=status(p.id)
  return installed(state)?<>
   <Toggle label={t(p.name)+' · '+t('启用')} value={state==='on'} change={v=>change(p.id,v?'on':'off')}/>
   {!active&&<button className="quiet" onClick={()=>pluginPage(p.id)}><I name="Settings" size={15}/>{t('设置')}</button>}
   <button className="plain-danger" onClick={()=>prompt({...p,mode:'remove'})}>{t('卸载')}</button>
  </>:<>
   {state==='saved'&&<button className="plain-danger" onClick={()=>prompt({...p,mode:'clear'})}>{t('删除数据')}</button>}
   <button className="quiet dl" onClick={()=>prompt({...p,mode:'install'})}><I name="Download" size={16}/>{t(state==='saved'?'重新安装':'下载并安装')}</button>
  </>
 }
 const entries=packages.filter(p=>filter==='all'||installed(status(p.id))===(filter==='installed'))
 const busy=percent>=0
 const install=ask?.mode==='install',deleteOnly=ask?.mode==='clear'
 const title=install?(percent<0?'下载并安装':percent<80?'下载中':'安装中'):deleteOnly?'删除数据':'卸载'
 return <div className="store">
  {!active&&<div className="store-tools">
   <div className="segment">{[['all','全部'],['installed','已安装'],['available','可安装']].map(([k,v])=><button key={k} onClick={()=>changeFilter(k)} aria-pressed={filter===k}>{t(v)}</button>)}</div>
   <small>{t('插件安装仅作演示，不会下载模型或改动电脑')}</small></div>}
  {(active?[active]:entries).map(p=><div className="plugin-row hub-row" data-plugin={p.id} key={p.id}>
   <span className="plugin-icon"><Diagram name={p.icon}/></span>
   <div className="row-name"><b>{t(p.name)}</b><span className={'plugin-state '+status(p.id)}>{t(statusName(status(p.id)))}</span><small>{t(p.desc)}</small></div>
   <div className="plugin-actions">{actions(p)}</div>
  </div>)}
  {!active&&!entries.length&&<div className="no-hits"><I name="Package" size={30}/>{t(filter==='installed'?'暂无已安装的插件':'暂无可安装的插件')}</div>}
  {active&&(installed(status(active.id))?groups(active.groups):<div className="not-installed"><h2>{t('安装后可用')}</h2><div>{active.groups.map(g=>t(g.title)).join(' · ')}</div><p>{t('插件安装仅作演示，不会下载模型或改动电脑')}</p></div>)}
  {ask&&<div className="hubModal" onClick={e=>{if(e.target===e.currentTarget)cancel()}}>
   <div role="alertdialog" aria-modal="true" aria-label={t(title)}>
    <div className="plugin-modal-icon"><Diagram name={ask.icon}/></div>
    <h3>{t(title)} · {t(ask.name)}</h3>
    <p>{t(install?ask.desc:'移除插件后可以重新安装')}</p>
    {busy?<div className="progress-line"><progress max={100} value={percent}/><b>{percent}%</b></div>:
     install?<p>{t('插件安装仅作演示，不会下载模型或改动电脑')}</p>:
     deleteOnly?<p>{t('此操作会清除本页保存的插件设置')}</p>:
     <label className="delete-data"><input type="checkbox" checked={purge} onChange={e=>mark(e.target.checked)}/>{t('删除设置与数据')}</label>}
    <div className="modal-actions">
     <button className="quiet" onClick={cancel} autoFocus>{t(busy?'取消下载':'取消')}</button>
     {!busy&&<button className={install?'primary':'destructive'} onClick={()=>install?setPercent(0):remove()}>
      {t(install?'下载并安装':deleteOnly?'删除数据':purge?'卸载并删除数据':'保留设置并卸载')}</button>}
    </div>
   </div>
  </div>}
 </div>
}
