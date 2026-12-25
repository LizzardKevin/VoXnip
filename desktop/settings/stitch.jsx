import React, { useContext, useEffect, useRef, useState } from 'react'
import { I, useHub } from '../../prototype/settings'
import { Plugins } from './agent'
import { Select } from './controls'

// One preview at a time. Rapid changes replace queued work, never an in-flight image.
function usePreview(ids, settings) {
  const { invoke } = useHub()
  const queue = useRef(Promise.resolve())
  const [result, update] = useState(null)
  const [attempt, retry] = useState(0)
  const key = React.useMemo(() => crypto.randomUUID(), [ids, settings, attempt])
  useEffect(() => {
    if (ids.length < 2) return
    const ticket = key
    let disposed = false, url, started = false
    const timeout = setTimeout(() => {
      queue.current = queue.current.then(async () => {
        if (disposed) return
        started = true
        try {
          const bytes = await invoke('history_stitch', { ids, ticket, settings })
          if (disposed) return
          url = URL.createObjectURL(new Blob([bytes], { type: 'image/png' }))
          const image = new Image()
          image.src = url
          await image.decode()
          if (!disposed) update({ key, ticket, url, size: image.naturalWidth + ' × ' + image.naturalHeight })
        } catch (error) {
          if (!disposed) update({ key, error: error || 'failed' })
        }
      })
    }, 100)
    return () => {
      disposed = true
      clearTimeout(timeout)
      if (url) URL.revokeObjectURL(url)
      if (started) invoke('history_stitch', { ids: [], ticket, settings: {} }).catch(() => {})
    }
  }, [ids, settings, key, invoke])
  return [result?.key === key ? result : null, () => retry((n) => n + 1)]
}

function Sequence({ ids, setOrder, disabled, Picture }) {
  const { t } = useHub()
  const [drag, setDrag] = useState(null)
  function move(from, to) {
    if (disabled || from === to || to < 0 || to >= ids.length) return
    const next = ids.slice()
    next.splice(to, 0, ...next.splice(from, 1))
    setOrder(next)
  }
  function hover(e) {
    if (drag?.pointer !== e.pointerId) return
    const list = e.currentTarget.closest('.join-sequence')
    const rect = list.getBoundingClientRect()
    if (e.clientY < rect.top + 22) list.scrollTop -= 14
    if (e.clientY > rect.bottom - 22) list.scrollTop += 14
    const row = document.elementFromPoint(e.clientX, e.clientY)?.closest('[data-join-row]')
    if (row && list.contains(row)) {
      const to = Number(row.dataset.joinRow)
      if (drag.to !== to) setDrag({ ...drag, to })
    }
  }
  return <div className="join-sequence">
    {ids.map((id, i) => <div key={id} data-join-row={i} data-moving={drag?.from === i}
      data-insert={drag?.to === i && drag.from !== i ? drag.from > i ? 'before' : 'after' : undefined}>
      <button className="join-grab" disabled={disabled} aria-label={t('按顺序选择图片') + ' ' + (i + 1)}
        onPointerDown={(e) => {
          if (e.button !== 0 || drag) return
          e.currentTarget.setPointerCapture(e.pointerId)
          setDrag({ from:i, to:i, pointer:e.pointerId })
        }}
        onPointerMove={hover}
        onPointerUp={(e) => {
          if (drag?.pointer !== e.pointerId) return
          move(i, drag.to)
          setDrag(null)
        }}
        onLostPointerCapture={() => setDrag(null)}
        onKeyDown={(e) => {
          if (e.key !== 'ArrowUp' && e.key !== 'ArrowDown') return
          e.preventDefault()
          move(i, i + (e.key === 'ArrowDown' ? 1 : -1))
        }}>
        <I name="GripVertical" size={15} /><b>{i + 1}</b><Picture id={id} thumb />
      </button>
      {[['上移','ArrowUp',-1],['下移','ArrowDown',1],['移出拼接','X',0]].map(([label,icon,offset]) =>
        <button key={icon} title={t(label)} aria-label={t(label)+' '+(i+1)} data-step={offset}
          disabled={disabled || (offset ? i+offset < 0 || i+offset >= ids.length : ids.length === 1)}
          onClick={() => offset ? move(i,i+offset) : setOrder(ids.filter(value => value !== id))}>
          <I name={icon} size={15} />
        </button>)}
    </div>)}
  </div>
}

export function Stitch({ ids, select, back, done, Picture, errors }) {
  const { t, afterSave, values } = useHub()
  const { plugins, localize } = useContext(Plugins)
  const provider = plugins.find(p => p.active && p.enabled && p.capability === 'stitch')
  const [settings, change] = useState({})
  const [notice, notify] = useState('')
  const [busy, block] = useState(false)
  const [result, retry] = usePreview(ids, settings)
  const value = (field) => settings[field.key] ?? provider.settingsValues?.[field.key] ?? field.default
  const layout = settings.layout ?? provider?.settingsValues?.layout ?? 'vertical'
  const fields = (provider?.settings || []).filter(f => f.type === 'choice' &&
    ['layout','fit','gap','background','columns'].includes(f.key) && (f.key !== 'columns' || layout === 'grid'))
  async function output(op) {
    if (busy || !result?.ticket) return
    block(true)
    notify('')
    try {
      await afterSave('history_action', { op, ids, ticket: result.ticket })
      if (op === 'stitch') await done()
      else notify(op === 'copy' ? '图片已复制' : '图片已保存')
    } catch (err) {
      notify(errors[err] ?? '未能完成操作，请重试。')
    } finally { block(false) }
  }
  const failed = result?.error
  return <div className="history-view join-preview" aria-busy={busy}>
    {fields.length > 0 && <div className="join-tools">
      {fields.map(f => <div key={f.key} data-field={f.key}><small>{localize(f.label)}</small>
        <Select label={localize(f.label)} value={value(f)} disabled={busy}
          items={Object.fromEntries(f.options.map(o => [o.value, localize(o.label)]))}
          change={(next) => { notify(''); change({...settings,[f.key]:next}) }} />
      </div>)}
    </div>}
    <div className="history-stage">
      <Sequence ids={ids} setOrder={next => {notify('');select(next)}} Picture={Picture} disabled={busy}/>
      <div className="history-preview" aria-busy={!result && ids.length >= 2}>
        {ids.length < 2 ? t('请再选一张图片')
          : failed ? <div><p>{t(errors[failed] || '拼接失败，请减少图片数量或改用统一尺寸。')}</p><button className="quiet" onClick={retry}>{t('重试拼接')}</button></div>
          : result ? <img src={result.url} alt={t('拼接预览')} draggable={false}/> : t('正在拼接')}
      </div>
    </div>
    <div className="history-actions">
      <button className="quiet" disabled={busy} onClick={back} data-join="back"><I name="ArrowLeft" size={16}/>{t('返回选图')}</button>
      <span role="status">{notice ? t(notice) : result?.size}</span>
      {[['stitch', values.history === 'off' ? '贴到桌面' : '加入历史'],['save','保存图片'],['copy','复制图片']].map(([op,title]) =>
        <button key={op} className={op === 'copy' ? 'primary' : 'quiet'} data-join={op}
          disabled={busy || !result?.ticket} onClick={() => output(op)}>{t(title)}</button>)}
    </div>
  </div>
}
