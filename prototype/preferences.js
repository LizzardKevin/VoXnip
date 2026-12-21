function openSettings(){showCenter()}
function applyCfg(key,value){
 cfg[key]=value
 if(['thick','color','typeSize'].includes(key)){
  for(const [id,s] of Object.entries(prefsFor)){
   if(key==='color')s.color=value
   if(key==='thick'&&!['blur','high'].includes(id))s.width=value
   if(key==='typeSize')s.font=value
  }
 }
 if(!cfg.useVoice&&active==='voice')active='move'
 document.body.style.setProperty('--accent',cfg.accentC)
 document.body.style.setProperty('--shade',cfg.shade/100)
 el('pin').style.opacity=cfg.pinAlpha/100
  if(['lineStyle','arrowHead','rounded','filled','bold','mask','maskSize','highAlpha','font','series'].includes(key))prefsFor={}
  frame.style.setProperty('--accent',cfg.accentC)
  frame.style.outlineWidth=(cfg.edge||2)+'px'
  frame.style.setProperty('--handle-radius',cfg.handles==='圆形'?'50%':'3px')
  el('pin').style.borderRadius=(cfg.pinRadius??10)+'px'
  el('pin').style.boxShadow=cfg.pinShadow===false?'none':''
  el('pin').style.borderWidth=cfg.pinOutline===false?'0':''
  el('pin').classList.toggle('through',!!cfg.passthrough)
  document.body.classList.toggle('still',cfg.motion===false)
 if(shade.hidden)toolbar()
}
function closeSettings(){
  SettingsCenter.hide();document.body.classList.remove('in-settings')
  topbar();document.documentElement.lang=SettingsCenter.localeOf(cfg.language)
  if(active==='voice'&&cfg.plugins.speech!=='on')active='move'
  if(cfg.invisible?.includes(active))active=cfg.order.find(n=>!cfg.invisible.includes(n))||'move'
 shade.hidden=true;hideTip();toolbar()
 el('actions').querySelector('[data-act=settings]').focus({preventScroll:true})
}
function hotkey(e){
 const name={PrintScreen:'Print Screen',' ':'Space',Control:'Ctrl'}[e.key]||e.key
 return [e.ctrlKey?'Ctrl':'',e.altKey?'Alt':'',e.shiftKey?'Shift':'',e.metaKey?'Win':'',name.length===1?name.toUpperCase():name].filter(Boolean).join(' + ')
}
