import React, { useEffect, useRef, useState } from 'react'
import { I, useHub } from '../../prototype/settings'
import { Row, Section, Select } from './controls'
import { Stitch } from './stitch'
import { SettingsSheet } from './plugin-settings'

export function History() {
  const { t, values, set } = useHub()
  const [joining, join] = useState(false)
  const [open, show] = useState(false)
  const [confirm, ask] = useState(false)
  const items = { final: t('仅保留成图'), editable: t('原图与批注'), off: t('不再记录') }
  const label = t('新截图保留内容')
  return (
    <Section title={t('截图历史')}>
      <Row label={label} mark="History" keywords={Object.values(items)}
        hint={values.history === 'editable' ? t('原图可还原遮挡内容，仅当前 Windows 账户可读。') : t('在本机保留最近 50 次截图，关闭后已有记录仍保留。')}>
        <Select label={label} items={items} value={values.history} change={(history) => set('history', history)} />
      </Row>
      <Row label={t('最近截图')} mark="Images" keywords={[t('拼接所选'), t('继续标注'), t('查看历史')]}>
        <button className="quiet" data-action="history" onClick={() => show(true)}>{t('查看历史')}</button>
      </Row>
      {open && <SettingsSheet title={t(joining ? '拼接预览' : '最近截图')} close={() => joining ? join(false) : confirm ? ask(false) : show(false)}>
        <Gallery confirm={confirm} ask={ask} joining={joining} join={join} />
      </SettingsSheet>}
    </Section>
  )
}

function Picture({ id, thumb = false }) {
  const { invoke, t } = useHub()
  const node = useRef(null)
  const [src, setSrc] = useState('')
  useEffect(() => {
    let closed = false, url
    const load = async () => {
      try {
        const bytes = await invoke('history_image', { id, thumb })
        if (closed) return
        url = URL.createObjectURL(new Blob([bytes], { type: 'image/png' }))
        setSrc(url)
      } catch {
        if (!closed) setSrc(null)
      }
    }
    const observer = new IntersectionObserver(([entry]) => {
      if (entry.isIntersecting) {
        observer.disconnect()
        load()
      }
    })
    observer.observe(node.current)
    return () => {
      closed = true
      observer.disconnect()
      if (url) URL.revokeObjectURL(url)
    }
  }, [id, thumb])
  return (
    <span className={thumb ? 'history-thumb' : 'history-preview'} ref={node}>
      {src ? <img src={src} draggable={false} alt="" /> : src === null && (thumb ? <I name="EyeOff" size={16} /> : t('请使用保存截图时的 Windows 账户查看。'))}
    </span>
  )
}

const errors = {
  changed: '剪贴板已变化，未覆盖',
  unreadable: '请使用保存截图时的 Windows 账户查看。',
  saveFailed: '无法保存，请检查保存位置。',
  editFailed: '无法打开编辑器，请检查屏幕尺寸。',
  tooLarge: '所选图片过大，请减少图片数量。',
  unavailable: '请在插件页启用对应的工具。',
}
const actions = [
  ['copy', 'Copy', '复制图片'],
  ['save', 'Save', '保存图片'],
  ['pin', 'Pin', '贴到桌面'],
  ['edit', 'SquarePen', '继续标注'],
  ['delete', 'Trash2', '删除记录'],
]

function Gallery({ confirm, ask, joining, join }) {
  const { t, values, afterSave } = useHub()
  const [catalog, update] = useState(null)
  const [active, setActive] = useState(null)
  const [selected, select] = useState([])
  const [busy, setBusy] = useState(false)
  const [notice, notify] = useState('')
  const entries = catalog?.entries ?? []
  const multi=catalog?.stitch
  const item = entries.find((entry) => entry.id === active) ?? entries[0]
  const date = new Intl.DateTimeFormat(document.documentElement.lang, { month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit' })
  const load = async () => {
    const next = await afterSave('history_list')
    update(next)
    select((old) => old.filter((id) => next.entries.some((entry) => entry.id === id)))
    return next
  }
  useEffect(() => {
    load().catch(() => notify('无法读取截图历史'))
  }, [])

  const choose = (id) => {
    ask(false)
    notify('')
    setActive(id)
  }
  async function act(op) {
    if (busy) return
    if (op === 'stitch') {
      notify('')
      return join(true)
    }
    if (op === 'delete' && !confirm) return ask(true)
    setBusy(true)
    ask(false)
    notify('')
    try {
      await afterSave('history_action', { op, ids: [item.id] })
      if (['delete', 'edit'].includes(op)) {
        const next = await load()
        const index = op === 'delete' ? entries.indexOf(item) : 0
        setActive((next.entries[index] ?? next.entries.at(-1))?.id)
      }
      if (op === 'copy') notify('图片已复制')
      if (op === 'save') notify('图片已保存')
      if (op === 'pin') notify('已贴到桌面')
    } catch (e) {
      notify(errors[e] ?? '未能完成操作，请重试。')
    } finally {
      setBusy(false)
    }
  }
  if (joining) return <Stitch ids={selected} select={select} Picture={Picture} errors={errors}
    back={() => join(false)} done={async () => {
      const next = await load()
      select([])
      setActive(next.entries[0]?.id)
      notify(values.history === 'off' ? '已贴到桌面' : '拼接图已加入历史')
      join(false)
    }} />
  return (
    <div className="history-view" aria-busy={busy}>
      {!item ? <p role="status">{notice ? t(notice) : catalog && t('暂无截图')}</p> : <>
        <div className="history-stage">
          <div className="history-list">
            {entries.map(({ id, created, width, height, editable }) => {
              const order = selected.indexOf(id)
              const time = date.format(created)
              return (
                <div key={id} data-active={item.id === id}>
                  <button type="button" disabled={busy} aria-pressed={item.id === id} onClick={() => choose(id)}>
                    <Picture id={id} thumb />
                    <span>{time}<small>{width} × {height} {editable && <I name="SquarePen" size={13} />}</small></span>
                  </button>
                  {multi && <button className="history-check" role="checkbox" aria-checked={order >= 0}
                    aria-label={t('按顺序选择图片') + ' · ' + time} disabled={busy || (order < 0 && selected.length >= 16)}
                    onClick={() => {
                      choose(id)
                      select(order >= 0 ? selected.filter((n) => n !== id) : [...selected, id])
                    }}>{order >= 0 && order + 1}</button>}
                </div>
              )
            })}
          </div>
          <Picture key={item.id} id={item.id} />
        </div>
        <div className="history-actions">
          {confirm ? <>
            <span>{t('删除这条截图记录？')}</span>
            <button autoFocus className="quiet" onClick={() => ask(false)}>{t('取消')}</button>
            <button className="quiet" data-history="confirm" onClick={() => act('delete')}>{t('确认删除')}</button>
          </> : <>
            {actions.map(([op, icon, title]) => {
              const label = op === 'edit' && !item.editable ? '添加标注' : title
              return (
              <button className="quiet" key={op} disabled={busy} title={t(label)} aria-label={t(label)}
                data-history={op} onClick={() => act(op)}><I name={icon} size={16} /><span>{t(label)}</span></button>
              )
            })}
            {catalog.stitch && <button className="primary" data-history="stitch" disabled={busy || selected.length < 2}
              onClick={() => act('stitch')}>{t('拼接所选')} ({selected.length})</button>}
          </>}
        </div>
      </>}
      {item && <p role="status">{busy ? '…' : t(notice || (catalog.failed ? '最近一次截图未能存入历史，请检查磁盘空间。'
        : catalog.stitch ? '按勾选顺序拼接 2 至 16 张成图。' : ''))}</p>}
      {!item && catalog?.failed && <p role="alert">{t('最近一次截图未能存入历史，请检查磁盘空间。')}</p>}
    </div>
  )
}
