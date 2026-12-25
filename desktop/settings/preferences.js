import { useEffect, useState, useRef } from 'react'
import { translator } from './labels'

export const invoke = window.__TAURI__.core.invoke
export const windowOp = (op) => invoke('settings_window', { op })
const changed = (current, delta) => Object.keys(delta).some((key) => current[key] !== delta[key])

export function usePreferences(initial) {
  const [config, apply] = useState(initial.settings)
  const [notice, note] = useState('')
  const latest = useRef(config),
    committed = useRef(config),
    last = useRef(Promise.resolve()),
    timer = useRef(),
    seq = useRef(0)
  const lang = config.language === 'auto' ? initial.systemLanguage : config.language

  const t = translator(lang)
  useEffect(() => () => clearTimeout(timer.current), [])
  useEffect(() => {
    document.documentElement.lang = lang
    document.title = t('截语 · 设置中心')
  }, [lang])

  // Save in order, skip superseded writes and restore the last confirmed
  // configuration on failure. Actions that use settings await this queue.
  function notify(s) {
    clearTimeout(timer.current)
    note(s)
    if (s) timer.current = setTimeout(() => note(''), 4600)
  }
  function update(delta) {
    if (!changed(latest.current, delta)) return
    const next = { ...latest.current, ...delta }
    latest.current = next
    apply(next)
    const id = ++seq.current
    const save = async () => {
      if (id !== seq.current) return
      try {
        await invoke('save_settings', { settings: next })
        committed.current = next
        if (seq.current === id) notify('')
      } catch (e) {
        if (seq.current === id) {
          latest.current = committed.current
          apply(committed.current)
          notify(lang === 'zh' ? String(e) : t('保存失败，原设置未改变'))
        }
      }
    }
    last.current = last.current.then(save)
  }
  function patch(values) {
    if (!changed(latest.current.editor, values)) return
    update({ editor: { ...latest.current.editor, ...values } })
  }
  function patchVoice(values) {
    if (!changed(latest.current.editor.voice, values)) return
    patch({ voice: { ...latest.current.editor.voice, ...values } })
  }
  async function operate(op) {
    await last.current
    windowOp(op)
  }

  const afterSave = (...args) => last.current.then(() => invoke(...args))
  return { config, t, lang, update, patch, patchVoice, notify, notice, operate, afterSave }
}
