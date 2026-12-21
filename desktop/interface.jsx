import React,{useEffect,useState,useRef} from 'react'
import {createRoot} from 'react-dom/client'
import {Context,Toggle,Slider,I,Diagram} from '../prototype/settings'
import {Themes} from '../prototype/customize'
import themes from '../prototype/themes.json'
import {lightInk} from '../prototype/catalog'
import {tr,languages} from '../prototype/locale'
import {getGlassRuntime} from '../prototype/vendor/liquid-glass/controls/glass/runtime'

const invoke=window.__TAURI__.core.invoke
const windowOp=op=>invoke('settings_window',{op})
const logo=document.querySelector('#logo').innerHTML
const icons=ICONS
const icon=(name,size)=>`<svg width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round">${icons[name].map(([tag,attrs])=>`<${tag} ${Object.entries(attrs).map(([k,v])=>k+'="'+v+'"').join(' ')}/>`).join('')}</svg>`
const local={
 '退出截语':['Quit VoXnip','Quitter VoXnip','終了','Salir de VoXnip','종료'],
 '开始截图':['Capture','Capturer','撮影','Capturar','캡처 시작'],
 '设置已生效':['Settings applied','Réglages appliqués','設定を反映しました','Ajustes aplicados','적용 완료'],
 '登录时在后台启动':['Start in the tray at sign-in','Démarrer en arrière-plan','ログイン時に起動','Iniciar en segundo plano','로그인 시 백그라운드에서 시작'],
 '已登记登录自启':['Registered at sign-in','Démarrage enregistré','ログイン時に起動します','Inicio registrado','시작 항목에 등록됨'],
 'Windows 已停用，打开启动应用':['Disabled in Windows · Open startup apps','Désactivé · Gérer le démarrage','Windows のスタートアップを開く','Desactivado · Ver inicio','Windows 시작 앱 열기'],
 '启动项指向另一个位置':['Startup points to another copy','Autre copie au démarrage','別の場所が登録されています','Otra copia registrada','다른 위치가 등록됨'],
 '无法读取启动项':['Unable to read startup state','État inconnu','状態を取得できません','Estado desconocido','상태 확인 불가'],
 '关闭设置后仍可用快捷键或单击托盘图标截图':['Use a shortcut or click the tray icon after closing settings.','Après fermeture, utilisez un raccourci ou l’icône de notification.','設定を閉じてもトレイやキーから撮影できます。','Al cerrar, usa el atajo o el icono de la bandeja.','설정을 닫아도 단축키나 트레이 아이콘으로 캡처할 수 있습니다.'],
 '拖动框选，双击或回车复制。右键或 Esc 取消。':['Drag to select, double-click or press Enter to copy. Right-click or Esc to cancel.','Sélectionnez puis double-cliquez ou appuyez sur Entrée. Échap pour annuler.','ドラッグで選択、ダブルクリックか Enter でコピー、Esc で中止。','Arrastra para seleccionar. Doble clic o Enter para copiar. Esc para cancelar.','드래그로 선택하고 더블 클릭이나 Enter로 복사하세요. Esc로 취소합니다.'],
 '显示选区尺寸':['Show selection size','Dimensions de la sélection','選択サイズを表示','Mostrar dimensiones','선택 크기 표시'],
 '已回退到纯色':['Using solid colors','Couleurs unies activées','単色を使用中','Colores sólidos activos','단색 모드 사용 중'],
 '保存失败，原设置未改变':['Could not apply changes','Échec de l’enregistrement','設定を反映できません','No se guardó el cambio','변경을 적용할 수 없습니다'],
 '最小化':['Minimize','Réduire','最小化','Minimizar','최소화'],
 '请使用组合键或功能键':['Press a shortcut or function key','Utilisez une combinaison ou une touche de fonction','組み合わせかファンクションキーを押してください','Usa una combinación o tecla de función','조합키 또는 기능키를 사용하세요']
}
const codes=['en','fr','ja','es','ko']
const scheme=matchMedia('(prefers-color-scheme:light)')
const plain=matchMedia('(prefers-reduced-transparency:reduce), (forced-colors:active)')
const pages=[['SlidersHorizontal','常规与外观'],['Keyboard','快捷键与系统接管'],['ScanLine','截图']]
const appRoot=createRoot(document.querySelector('#hub'))
function Row({label,mark,hint,children}){
 return <div className="hub-row"><Diagram name={mark}/><div className="row-name">{label}{hint&&<small>{hint}</small>}</div><div className="row-control">{children}</div></div>
}
function Section({title,children}){return <section className="hub-section"><h2>{title}</h2>{children}</section>}
function Panel({initial}){
 const [config,apply]=useState(initial.settings)
 const [section,to]=useState(0),[boot,setBoot]=useState(initial.startup)
 const [record,setRecord]=useState(-1),[notice,note]=useState('')
 const [nativeGlass,applied]=useState(null),[slow,slower]=useState(false)
 const [controls,loaded]=useState(false)
 const [system,refresh]=useState({light:scheme.matches,plain:plain.matches})
 const [saving,setSaving]=useState(false)
 const activeChannel=useRef(null)
 const latest=useRef(config),committed=useRef(config),last=useRef(Promise.resolve()),timer=useRef(),seq=useRef(0)
 const lang=config.language==='auto'?initial.systemLanguage:config.language
 const t=s=>local[s]?.[codes.indexOf(lang)]??tr(s,lang)
 const accent=themes[config.brand]
 const theme=config.theme==='auto'?(system.light?'light':'dark'):config.theme
 const [signal,label]=theme==='dark'?[accent,accent]:lightInk[config.brand]
 const requestGlass=!system.plain&&config.material!=='solid'&&!(slow&&config.material==='auto')
 const glass=nativeGlass&&requestGlass
 const keys=[config.shortcut,...config.additional]
 const resetLabel=t('恢复默认')+' · '+initial.defaultShortcut
 function resetShortcut(){
  edit(-1)
  const shortcut=initial.defaultShortcut
  // Keep the old primary in the freed slot if the default was already an extra.
  const additional=config.additional.map(key=>key===shortcut?config.shortcut:key)
  update({shortcut,additional})
 }
 function notify(s){
  clearTimeout(timer.current);note(s);timer.current=setTimeout(()=>note(''),4600)
 }
 function update(delta){
  const next={...latest.current,...delta}
  latest.current=next
  apply(next)
  const id=++seq.current
  const save=async()=>{
   if(id!==seq.current)return
   try{
    await invoke('save_settings',{settings:next})
    committed.current=next
    if(seq.current===id)notify('')
   }catch(e){
    if(seq.current===id){
     latest.current=committed.current
     apply(committed.current)
     notify(lang==='zh'?String(e):t('保存失败，原设置未改变'))
    }
   }
  }
  last.current=last.current.then(save)
 }
 async function operate(op){
  await last.current
  windowOp(op)
 }
 function edit(i){
  setRecord(i)
  activeChannel.current=null
  if(i<0){windowOp('stop-record');return}
  const channel=new window.__TAURI__.core.Channel()
  activeChannel.current=channel
  channel.onmessage=key=>{
   if(activeChannel.current!==channel)return
   if(keys.some((s,j)=>i!==j&&s===key)||key==='Win + Shift + S'||key==='Win + L'){
    notify(t('快捷键不可用'));return
   }
   const next=keys.slice();next[i]=key
   edit(-1)
   update({shortcut:next[0],additional:next.slice(1)})
  }
  invoke('record_shortcut',{channel}).catch(e=>{edit(-1);notify(String(e))})
 }
 function remember(e){
  if(record<0){
   if(e.key==='Escape')operate('close')
   return
  }
  if(e.key==='Tab'){edit(-1);return}
  e.preventDefault()
  if(e.key==='Escape'){edit(-1);return}
  if(e.repeat||['Control','Alt','Shift','Meta'].includes(e.key))return
  // WebView2 can receive the combination directly when it owns keyboard focus.
  const key=e.code.replace(/^(Key|Digit)/,'')
  if(activeChannel.current&&!e.getModifierState('AltGraph')&&
      /^([A-Z0-9]|Space|F([1-9]|1\d|2[0-4]))$/.test(key)&&
      (e.altKey||e.ctrlKey||e.metaKey||/^F\d+$/.test(key))){
   const modifiers=[e.ctrlKey&&'Ctrl',e.altKey&&'Alt',e.shiftKey&&'Shift',e.metaKey&&'Win']
   activeChannel.current.onmessage([...modifiers.filter(Boolean),key].join(' + '))
   return
  }
  notify(t('请使用组合键或功能键'))
 }
 async function setStartup(enable){
  setSaving(true)
  try{setBoot(await invoke('set_startup',{enable}))}
  catch(e){notify(String(e))}
  finally{setSaving(false)}
 }
 useEffect(()=>{
  function focus(){invoke('startup_state').then(setBoot,()=>setBoot('unknown'))}
  function change(){refresh({light:scheme.matches,plain:plain.matches})}
  window.addEventListener('focus',focus)
  window.addEventListener('blur',()=>{activeChannel.current=null;setRecord(-1)})
  for(const q of [scheme,plain])q.addEventListener('change',change)
  windowOp('show')
 },[])
 useEffect(()=>{
  document.documentElement.lang=lang;document.title=t('截语 · 设置中心')
 },[lang])
 useEffect(()=>{
  let live=true
  invoke('set_glass',{enabled:requestGlass}).then(ok=>{if(live)applied(ok)},()=>{if(live)applied(false)})
  if(requestGlass)getGlassRuntime().then(()=>{if(live)loaded(true)},()=>{if(live)loaded(false)})
  return ()=>{live=false}
 },[requestGlass])
 useEffect(()=>{
  if(!glass||config.material!=='auto')return
  let count=0,raf=0
  function sample(){
   if(raf||document.hidden)return
   raf=requestAnimationFrame(()=>{
    const start=performance.now()
    raf=requestAnimationFrame(()=>{
     raf=0
     if(document.hidden)return
     count=performance.now()-start>55?count+1:0
     if(count>=3)slower(true)
    })
   })
  }
  window.addEventListener('pointerup',sample)
  return ()=>{cancelAnimationFrame(raf);window.removeEventListener('pointerup',sample)}
 },[glass,config.material])
 const toggle=(key,title,mark,hint)=>(
   <Row label={t(title)} mark={mark} hint={hint&&t(hint)}><Toggle label={t(title)} value={config[key]} change={v=>update({[key]:v})}/></Row>
 )
 const choices=(key,title,mark,dict)=>(
  <Row label={t(title)} mark={mark}><div className="segment" role="group" aria-label={t(title)}>
    {Object.entries(dict).map(([v,s])=><button key={v} aria-pressed={v===config[key]} onClick={()=>{if(key==='material')slower(false);update({[key]:v})}}>{t(s)}</button>)}
  </div></Row>
 )
 const slider=(id,label,ic,min,max,unit)=>(
  <Row label={t(label)} mark={ic}><Slider r={{label:t(label),opts:[min,max,unit]}} value={config[id]} change={v=>update({[id]:v})}/></Row>
 )
 function recorder(index){
  const active=record===index
  return <button className={'captureKey '+(active?'keyActive':'')} aria-label={t(index?'附加截图键':'截图快捷键')+(index||'')} onBlur={()=>{if(active)edit(-1)}} onClick={e=>{e.currentTarget.focus();edit(index)}}>
   {active?t('请按下新快捷键'):<>{keys[index].split(' + ').map(k=><kbd key={k}>{k}</kbd>)}<I name="SquarePen" size={15}/></>}
  </button>
 }
 const status=boot==='disabled'?<button onClick={()=>invoke('open_startup_panel')}>{t('Windows 已停用，打开启动应用')}</button>:
  t(({on:'已登记登录自启',different:'启动项指向另一个位置',unknown:'无法读取启动项'})[boot]||'登录时在后台启动')
 const drag=e=>{if(e.button===0&&!e.target.closest('button'))windowOp('drag')}
 return <Context.Provider value={{icon,t,glass:glass&&controls,theme,accent}}>
 <div className="window-shell" data-theme={theme}>
 <div className={'window-content '+(glass?'native-glass':'solid')}>
  <div className="settings-layout" data-size={config.size==='compact'?'紧凑':'宽松'} onKeyDown={remember}
    style={{'--lime':accent,'--signal':label,'--icon-accent':signal,'--accent':accent}}>
   <svg width="0" height="0" aria-hidden="true" style={{position:'absolute'}}><defs>
    <linearGradient id="icon-split" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="24" y2="24"><stop offset="50%" stopColor="var(--ink-icon)"/><stop offset="50%" stopColor="var(--icon-accent)"/></linearGradient>
   </defs></svg>
   <aside className="side-rail">
    <div className="hub-name" onMouseDown={drag}><span className="symbol" dangerouslySetInnerHTML={{__html:logo}}/></div>
    <nav>{pages.map(([mark,title],i)=><button key={title} aria-current={section===i?'page':undefined} onClick={()=>{edit(-1);to(i)}}><I name={mark}/>{t(title)}</button>)}</nav>
    <div className="version">VoXnip · 0.2.0</div>
    <button className="exit" onClick={()=>operate('quit')}><I name="Power" size={16}/>{t('退出截语')}</button>
   </aside>
   <div className="hub-content">
    <div className="hub-title" onMouseDown={drag}>
     <h1>{t(pages[section][1])}</h1>
     <button title={t('最小化')} aria-label={t('最小化')} onClick={()=>windowOp('minimize')}><I name="Minus"/></button>
     <button data-close aria-label={t('关闭设置')} title={t('关闭设置')} onClick={()=>operate('close')}><I name="X"/></button>
    </div>
    <div className="hub-scroll" key={section}>
     {section===0&&<>
      <Section title={t('启动与运行')}>
       <Row label={t('登录后自动启动')} mark="start" hint={status}><div inert={saving||boot==='unknown'||boot==='different'||undefined}><Toggle value={boot==='on'||boot==='disabled'} label={t('登录后自动启动')} change={setStartup}/></div></Row>
       <Row label={t('托盘菜单')} mark="tray" hint={t('关闭设置后仍可用快捷键或单击托盘图标截图')}><kbd>{config.shortcut}</kbd></Row>
      </Section>
      <Section title={t('界面外观')}>
       {choices('theme','明暗模式','theme',{auto:'跟随系统',light:'浅色',dark:'深色'})}
       <Row label={t('主题')} mark="Palette"><Themes value={config.brand} change={brand=>update({brand})}/></Row>
       {choices('material','界面材质','glass',{auto:'自动',glass:'液态玻璃',solid:'纯色'})}
       {choices('size','界面尺寸','CaseSensitive',{compact:'紧凑',roomy:'宽松'})}
       <Row label={t('显示语言')} mark="Languages"><div className="menu-select"><select aria-label={t('显示语言')} value={config.language} onChange={e=>update({language:e.target.value})}>{Object.entries(languages).map(([k,v])=><option key={k} value={k}>{k==='auto'?t(v)+' · '+languages[initial.systemLanguage]:v}</option>)}</select><I name="ChevronDown" size={16}/></div></Row>
      </Section>
     </>}
     {section===1&&<>
      <Section title={t('系统截图键')}>
       {toggle('print','Print Screen','Keyboard')}
       {toggle('winS','Win + Shift + S','Monitor')}
      </Section>
      <Section title={t('截图快捷键')}>
       <Row label={t('截图')} mark="ScanLine">{recorder(0)}
        {config.shortcut!==initial.defaultShortcut&&<button className="inline-action" title={resetLabel}
          aria-label={resetLabel} onClick={resetShortcut}><I name="RotateCcw" size={16}/></button>}
       </Row>
       <Row label={t('添加截图快捷键')} mark="Plus" hint={t('最多添加两个组合键')}><div className="extra">
        {config.additional.map((key,i)=><div className="line-item" key={i}>{recorder(i+1)}
        <button aria-label={t('移除快捷键')+String(i+1)} className="inline-action" onClick={()=>update({additional:config.additional.filter((_,j)=>j!==i)})}><I name="X" size={16}/></button></div>)}
        {keys.length<3&&<button className="quiet" onBlur={()=>{if(record===keys.length)edit(-1)}} onClick={e=>{e.currentTarget.focus();edit(keys.length)}}>{record===keys.length?t('请按下新快捷键'):<><I name="Plus" size={16}/>{t('添加')}</>}</button>}
       </div></Row>
      </Section>
      <Section title={t('鼠标操作')}>
       {['中键','前进键','后退键'].map((s,i)=><Row key={s} label={t(s)} mark="Mouse"><Toggle label={t(s)} value={config.mouse[i]} change={v=>update({mouse:config.mouse.map((b,k)=>i===k?v:b)})}/></Row>)}
      </Section>
     </>}
     {section===2&&<>
      <div className="demo-selection" aria-hidden="true"><div style={{border:config.edge+'px solid '+accent,boxShadow:'0 0 0 600px rgba(0,0,0,'+config.shade/100+')'}}>{config.showMeasure&&<span>640 × 360</span>}</div></div>
      <Section title={t('选区与辅助信息')}>
       {toggle('showMeasure','显示选区尺寸','crop')}
       {slider('shade','选区外暗度','Moon',15,85,'%')}
       {slider('edge','边框粗细','Square',1,5,' px')}
      </Section>
      <Section title={t('完成与取消')}>
       {toggle('dbl','双击选区复制','MousePointerClick')}
       {toggle('fullDouble','双击左键截取全屏','Expand','自由框选时，未选区域直接双击即可复制全屏')}
      </Section>
     </>}
    </div>
    <div className="hub-foot">
     <div role="status" className={'save-status '+(notice?'error':'')}>{notice||<>
       <I name="Info" size={16}/>{t(section===2?'拖动框选，双击或回车复制。右键或 Esc 取消。':!glass&&config.material!=='solid'&&nativeGlass!==null?'已回退到纯色':'设置已生效')}
     </>}</div>
     <button className="primary" onClick={()=>operate('capture')}><I name="ScanLine" size={18}/>{t('开始截图')}</button>
    </div>
   </div>
  </div>
 </div></div></Context.Provider>
}
invoke('preferences').then(initial=>appRoot.render(<Panel initial={initial}/>)).catch(error=>{
 appRoot.render(<div className="desktop-notice">{String(error)}<button onClick={()=>windowOp('quit')}>退出</button></div>)
 windowOp('show')
})
