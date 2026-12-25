import React, { useState, useEffect, useRef } from 'react'
import { I, useHub } from '../../prototype/settings'
import { Toggle } from './lenses'
import { Row, Section, WindowToggle } from './controls'
import { ToolKeys } from './annotation'
import { invoke, windowOp } from './preferences'

export function useShortcutRecorder({ config, t, notify, update }) {
  const [record, setRecord] = useState(-1)
  const activeChannel = useRef(null)
  const keys = [config.shortcut, ...config.additional]
  useEffect(() => {
    function blur() {
      activeChannel.current = null
      setRecord(-1)
    }
    window.addEventListener('blur', blur)
    return () => window.removeEventListener('blur', blur)
  }, [])
  function edit(i) {
    if (i < 0 && !activeChannel.current) return
    setRecord(i)
    activeChannel.current = null
    if (i < 0) {
      windowOp('stop-record')
      return
    }
    const channel = new window.__TAURI__.core.Channel()
    activeChannel.current = channel
    channel.onmessage = (key) => {
      if (activeChannel.current !== channel) return
      if (
        keys.some((s, j) => i !== j && s === key) ||
        ['Win + Shift + S', 'Shift + Win + S', 'Win + L'].includes(key)
      ) {
        notify(t('快捷键不可用'))
        return
      }
      const next = keys.slice()
      next[i] = key
      edit(-1)
      update({ shortcut: next[0], additional: next.slice(1) })
    }
    invoke('record_shortcut', { channel }).catch((e) => {
      edit(-1)
      notify(String(e))
    })
  }

  function remember(e) {
    if (e.key === 'Tab') {
      edit(-1)
      return
    }
    e.preventDefault()
    if (e.key === 'Escape') {
      edit(-1)
      return
    }
    if (e.repeat || ['Control', 'Alt', 'Shift', 'Meta'].includes(e.key)) return
    // WebView2 can receive the combination directly when it owns keyboard focus.
    const key = e.code.replace(/^(Key|Digit)/, '')
    if (
      activeChannel.current &&
      !e.getModifierState('AltGraph') &&
      /^([A-Z0-9]|Space|F([1-9]|1\d|2[0-4]))$/.test(key) &&
      (e.altKey || e.ctrlKey || e.metaKey || /^F\d+$/.test(key))
    ) {
      const modifiers = [e.ctrlKey && 'Ctrl', e.altKey && 'Alt', e.shiftKey && 'Shift', e.metaKey && 'Win']
      activeChannel.current.onmessage([...modifiers.filter(Boolean), key].join(' + '))
      return
    }
    notify(t('请使用组合键或功能键'))
  }

  return { keys, edit, record, remember }
}

export function Shortcuts({ initial, shortcuts }) {
  const { config, t, update } = useHub()
  const { keys, record, edit } = shortcuts
  const resetLabel = t('恢复默认') + ' · ' + initial.defaultShortcut
  function resetShortcut() {
    edit(-1)
    const shortcut = initial.defaultShortcut
    // Keep the old primary in the freed slot if the default was already an extra.
    const additional = config.additional.map((key) => (key === shortcut ? config.shortcut : key))
    update({ shortcut, additional })
  }

  function recorder(index) {
    const active = record === index
    return (
      <button
        className={'captureKey ' + (active ? 'keyActive' : '')}
        aria-label={t(index ? '附加截图键' : '截图快捷键') + (index || '')}
        onBlur={() => {
          if (active) edit(-1)
        }}
        onClick={(e) => {
          e.currentTarget.focus()
          edit(index)
        }}
      >
        {active ? (
          t('请按下新快捷键')
        ) : (
          <>
            {keys[index].split(' + ').map((k) => (
              <kbd key={k}>{k}</kbd>
            ))}
            <I name="SquarePen" size={15} />
          </>
        )}
      </button>
    )
  }

  return (
    <>
      <Section title={t('系统截图键')}>
        <WindowToggle name="print" title="Print Screen" mark="Keyboard" />
        <WindowToggle name="winS" title="Win + Shift + S" mark="Monitor" />
      </Section>
      <Section title={t('截图快捷键')}>
        <Row label={t('截图')} mark="ScanLine" keywords={[config.shortcut]}>
          {recorder(0)}
          {config.shortcut !== initial.defaultShortcut && (
            <button
              className="inline-action"
              title={resetLabel}
              aria-label={resetLabel}
              onClick={resetShortcut}
            >
              <I name="RotateCcw" size={16} />
            </button>
          )}
        </Row>
        <Row
          label={t('添加截图快捷键')}
          mark="Plus"
          hint={t('最多添加两个组合键')}
          keywords={config.additional}
        >
          <div className="extra">
            {config.additional.map((key, i) => (
              <div className="line-item" key={i}>
                {recorder(i + 1)}
                <button
                  aria-label={t('移除快捷键') + String(i + 1)}
                  className="inline-action"
                  onClick={() => update({ additional: config.additional.filter((_, j) => j !== i) })}
                >
                  <I name="X" size={16} />
                </button>
              </div>
            ))}
            {keys.length < 3 && (
              <button
                className="quiet"
                onBlur={() => {
                  if (record === keys.length) edit(-1)
                }}
                onClick={(e) => {
                  e.currentTarget.focus()
                  edit(keys.length)
                }}
              >
                {record === keys.length ? (
                  t('请按下新快捷键')
                ) : (
                  <>
                    <I name="Plus" size={16} />
                    {t('添加')}
                  </>
                )}
              </button>
            )}
          </div>
        </Row>
      </Section>
      <Section title={t('鼠标操作')}>
        {['中键', '前进键', '后退键'].map((s, i) => (
          <Row key={s} label={t(s)} mark="Mouse">
            <Toggle
              label={t(s)}
              value={config.mouse[i]}
              change={(v) => update({ mouse: config.mouse.map((b, k) => (i === k ? v : b)) })}
            />
          </Row>
        ))}
      </Section>
      <ToolKeys />
    </>
  )
}
