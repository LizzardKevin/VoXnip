import React, { useState } from 'react'
import { I, useHub } from '../../prototype/settings'
import { Row, Select } from './controls'
import { SettingsSheet } from './plugin-settings'
import { ColorPicker } from './color-picker'
import defaults from '../editor.json'


const compass = ['↑','↗','→','↘','↓','↙','←','↖']
const keyOf = ({tool,variant}) => variant ? tool + ':' + variant : tool
function choice(value) {
  const [tool,variant] = value.split(':')
  return variant ? {tool,variant} : {tool}
}

function RingSettings({options, close}) {
  const {t, api, values, set, accent} = useHub()
  const [picking,showPicker]=useState(false)
  const [index, select] = useState(0)
  const ring = values.ring || defaults.ring
  const active = ring[index]
  const colors = values.pens.map(c=>c || accent)
  const change = slot => set('ring',ring.map((item,i)=>i===index?slot:item))
  const names = {tool:t('标注工具'),swatch:t('跟随色板'),color:t('自定义颜色'),picker:t('取色'),palette:t('调色盘'),empty:t('留空')}
  const color = slot => slot.kind === 'swatch' ? colors[slot.index] : slot.color
  const name = slot => slot.kind === 'tool' ? options[keyOf(slot.choice)] : color(slot) || names[slot.kind]
  function switchKind(kind){
    if(kind==='tool') change({kind,choice:{tool:'pen'}})
    else if(kind==='color') change({kind,color:color(active) || colors[1]})
    else if(kind==='swatch') change({kind,index:0})
    else change({kind})
  }
  return <SettingsSheet title={t('中键轮盘')} close={close}>
    <div className="ring-editor">
      <div className="ring-preview">
        {ring.map((slot,i)=>{
          const p = i*Math.PI/4
          const label = compass[i]+' '+name(slot)
          return <button key={i} className="ring-cell" aria-label={label} title={label} aria-pressed={i===index}
            style={{left:50+36*Math.sin(p)+'%',top:50-36*Math.cos(p)+'%'}} onClick={()=>select(i)}>
            {slot.kind==='tool' ? <span className="glyph" aria-hidden="true" dangerouslySetInnerHTML={{__html:api.toolIcon(slot.choice.tool,slot.choice.variant ?? values.toolVariants[slot.choice.tool])}}/>
              : color(slot) ? <i style={{background:color(slot)}}/>
              : slot.kind==='empty' ? '–' : <I name={slot.kind==='picker'?'Pipette':'Palette'} size={20}/>}
          </button>
        })}
        <strong>{compass[index]}</strong>
      </div>
      <div className="ring-options">
        <label>{compass[index]}　{t('快捷操作')}</label>
        <Select label={t('快捷操作')} value={active.kind} items={names} change={switchKind}/>
        {active.kind==='tool' && <Select label={t('标注工具')} items={options} value={keyOf(active.choice)} change={v=>change({kind:'tool',choice:choice(v)})}/>}
        {active.kind==='swatch' && <div className="ring-swatches">{colors.map((c,i)=>
          <button key={i} style={{background:c}} aria-label={t('跟随色板')+' '+(i+1)} aria-pressed={active.index===i} onClick={()=>change({kind:'swatch',index:i})}/>
        )}</div>}
        {active.kind==='color' && <button className="ring-color" onClick={()=>showPicker(true)}>
          <i style={{background:active.color}}/>{active.color.toUpperCase()}
        </button>}
        {picking&&<ColorPicker value={active.color} close={()=>showPicker(false)} apply={color=>change({kind:'color',color})}/>}
        <button className="quiet" onClick={()=>set('ring',structuredClone(defaults.ring))}>{t('重置轮盘')}</button>
      </div>
    </div>
  </SettingsSheet>
}

export function QuickTools({tools,variants}) {
  const {t,values,set} = useHub()
  const [open,show]=useState(false)
  const options={}
  for (const [id,[,label]] of Object.entries(tools)) {
    options[id]=t(label)
    for (const [mode,[,title]] of Object.entries(variants[id] || {})) options[id+':'+mode]=t(title)
  }
  return <>
    <Row label={t('框选后首选工具')} mark="MousePointer2" keywords={Object.values(options)}>
      <Select label={t('框选后首选工具')} value={values.startTool?keyOf(values.startTool):'move'}
        items={options} change={v=>set('startTool',v==='move'?null:choice(v))}/>
    </Row>
    <Row label={t('中键轮盘')} mark="Palette" hint={t('按住中键滑向工具或颜色，松开选中，回中心取消')}>
      <button className="quiet" data-edit-ring onClick={()=>show(true)}>{t('自定义轮盘')}</button>
    </Row>
    {open&&<RingSettings options={options} close={()=>show(false)}/>}
  </>
}
