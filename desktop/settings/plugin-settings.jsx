import React, { useLayoutEffect, useRef, useState } from 'react'
import { Context, I, useHub } from '../../prototype/settings'
import { Toggle } from './lenses'
import { Field, Row, Select } from './controls'

const marks = {
  termsCode: 'Keyboard', termsFrontend: 'Monitor', termsComposition: 'Palette', termsDiagram: 'Layers',
  language: 'Languages', minFont: 'CaseSensitive', correct: 'Check', compact: 'Minimize2',
  keepWarm: 'RefreshCw', firstOnly: 'QrCode', step: 'Layers', mode: 'Pencil', interval: 'GalleryVerticalEnd',
}

// Keep a search result focused on the plugin. Its dialog always shows all settings.
export function SettingsSheet({ title, close, children }) {
  const hub = useHub()
  const ref = useRef(null)
  useLayoutEffect(() => {
    const dialog = ref.current
    dialog.showModal()
    return () => dialog.close()
  }, [])
  return (
    <dialog
      className="plugin-dialog plugin-options"
      aria-label={title}
      ref={ref}
      onKeyDown={(e) => e.stopPropagation()}
      onCancel={(e) => {
        e.preventDefault()
        close()
      }}
    >
      <div className="plugin-heading">
        <I name="SlidersHorizontal" size={22} />
        <h2><bdi>{title}</bdi></h2>
        <button className="quiet" aria-label={hub.t('完成')} data-action="done" onClick={close}>
          <I name="X" size={16} />
        </button>
      </div>
      <div className="plugin-body">
        <Context.Provider value={{ ...hub, terms: [] }}>{children}</Context.Provider>
      </div>
    </dialog>
  )
}

export function SettingsButton({ title, children }) {
  const { t } = useHub()
  const [open, setOpen] = useState(false)
  return (
    <>
      <button className="quiet" data-action="settings" title={t('插件设置')}
        aria-label={t('插件设置') + ' · ' + title} onClick={() => setOpen(true)}>
        <I name="SlidersHorizontal" size={16} />
        {t('设置')}
      </button>
      {open && <SettingsSheet title={title} close={() => setOpen(false)}>{children}</SettingsSheet>}
    </>
  )
}

export function PluginOptions({ info, localize, configure, busy, keys }) {
  const { t } = useHub()
  const [error, setError] = useState(false)
  if (info.format === 1 && info.capability === 'handwriting') {
    return <Field name="handwriting" title="画笔手写识别" icon="Pencil"
      items={{ prompt: '识别后提示', auto: '自动转换', off: '关' }} />
  }
  async function update(key, value) {
    setError(false)
    try {
      await configure(info.id, { ...info.settingsValues, [key]: value })
    } catch {
      setError(true)
    }
  }
  return (
    <>
      {info.settings.filter((f) => !keys || keys.includes(f.key)).map((field) => {
        const label = localize(field.label)
        const value = info.settingsValues[field.key] ?? field.default
        const change = (next) => update(field.key, next)
        return (
          <Row key={field.key} label={label} keywords={field.options?.map((o) => localize(o.label))} mark={Object.hasOwn(marks, field.key) ? marks[field.key] : 'SlidersHorizontal'}>
            {field.type === 'toggle'
              ? <Toggle label={label} value={value} change={(next) => !busy && change(next)} />
              : <Select label={label} value={value} disabled={busy} change={change}
                  items={Object.fromEntries(field.options.map((o) => [o.value, localize(o.label)]))} />}
          </Row>
        )
      })}
      {error && <p className="plugin-warning" role="alert">{t('插件操作失败，请重试')}</p>}
    </>
  )
}
