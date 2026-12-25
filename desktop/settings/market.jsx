import React, { useContext, useEffect, useState } from 'react'
import { I, useHub } from '../../prototype/settings'
import { Section } from './controls'
import { SettingsSheet } from './plugin-settings'
import { useMatches } from './search'
import { Plugins, downloadErrors } from './agent'

const entries = {
  qwen: ['VoXnip Agent','Sparkles','精简、纠错、翻译和分析选区','内置本地推理引擎，约 23 MB · 文字与视觉模型另下载','Qwen3.5'],
  recognition: ['综合识别','ScanText','文字、手写与二维码识别','拖动选择高亮文字，按 Ctrl+C 复制','OCR QR'],
  translate: ['选区翻译','Languages','直接翻译截图或选中的文字','翻译需要启用 Agent 并下载本机模型'],
  redact: ['智能脱敏','Layers','识别并遮挡敏感信息','单击切换遮挡区域，确认前请检查遗漏'],
  table: ['提取表格','Table2','识别表格并保留行列','复制后粘贴到表格软件，核对数字与空单元格','Excel TSV'],
  palette: ['生成色卡','Palette','从照片或设计稿生成 5 至 7 色的色卡','预览后可复制或保存 PNG，色块仅标注色号','Palette HEX PNG'],
  stitch: ['图片拼接','GalleryVerticalEnd','横向、纵向或网格拼接图片','在截图历史中调序、预览并导出']
}

function Tile({id,installed,open}){
  const {t}=useHub()
  const [name,icon,summary,,keywords]=entries[id]
  const visible=useMatches(t(name),t(summary),keywords,t('下载安装'))
  if(!visible)return null
  return <button className="market-tile hub-row" data-action={id==='qwen'?'get-agent':undefined}
    data-market={id} onClick={()=>open(id)}>
    <span className="market-icon"><I name={icon} size={26}/></span>
    <b>{t(name)}</b>
    {installed&&<span className="market-ok" aria-label={t('已安装')}><I name="Check" size={13}/></span>}
  </button>
}

export function Market(){
  const {t,invoke}=useHub()
  const {plugins,show,busy,setBusy}=useContext(Plugins)
  const [selected,open]=useState(null)
  const [progress,report]=useState(null)
  const [error,problem]=useState('')
  const [bundled,local]=useState([])
  useEffect(()=>{invoke('bundled_plugins').then(local)},[invoke])
  const installed=id=>plugins.find(p=>p.official&&p.id==='org.voxnip.'+id)
  const [name,icon,summary,hint]=entries[selected]||[]
  const current=installed(selected)
  const latest=MARKET_VERSIONS[selected]
  const upgrade=current && latest.localeCompare(current.version,'en',{numeric:true})>0
  function close(){
    if(progress!==null){invoke('cancel_plugin_fetch');return}
    problem('')
    open(null)
  }
  async function download(fromLocal){
    const events=new window.__TAURI__.core.Channel()
    events.onmessage=report
    report(0)
    problem('')
    setBusy(true)
    try{
      const result=await invoke('fetch_official',{events,id:selected,local:fromLocal})
      open(null)
      show({step:'preview',...result,previous:installed(selected)})
    }catch(e){
      if(e!=='cancelled')problem(downloadErrors[e]||'插件操作失败，请重试')
    }finally{
      setBusy(false)
      report(null)
    }
  }
  return <Section title={t('官方插件市场')}>
    <div className="market-grid">
      {Object.keys(entries).map(id=><Tile key={id} id={id} installed={installed(id)} open={open}/>)}
    </div>
    {selected&&<SettingsSheet title={t(name)} close={close}>
      <div className="market-details">
        <span className="market-icon"><I name={icon} size={38}/></span>
        <strong>{t(summary)}</strong>
        <p>{t(hint)}</p>
        {error&&<p role="alert">{t(error)}</p>}
        {current&&<b>{t('已安装')} · {current.version}{upgrade&&' → '+latest}</b>}
        {current&&!upgrade?null:
        progress!==null?<><progress value={progress} max="100"/><button className="quiet" onClick={close}>{t('取消')}</button></>:
        <div className="market-actions">
          {bundled.includes(selected)&&<button className="quiet" disabled={busy} onClick={()=>download(true)}>{t('从本地包安装')}</button>}
          <button className="quiet" disabled={busy} data-market-install onClick={()=>download(false)}>
            <I name="Download" size={16}/>GitHub · {t('下载安装')}
          </button>
        </div>}
      </div>
    </SettingsSheet>}
  </Section>
}
