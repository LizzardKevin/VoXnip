import React, { useEffect, useState } from 'react'
import { I, useHub } from '../../prototype/settings'
import { Themes } from '../../prototype/customize'
import themes from '../../prototype/themes.json'
import { lightInk, themeKeywords } from '../../prototype/catalog'
import { languages } from '../../prototype/locale'
import { Row, Section, Select } from './controls'
import { Toggle } from './lenses'
import { useGlassMotion } from './glass'
import { invoke } from './preferences'

const scheme = matchMedia('(prefers-color-scheme:light)')
const plain = matchMedia('(prefers-reduced-transparency:reduce), (forced-colors:active)')

export function useAppearance(config) {
  const [nativeGlass, applied] = useState(null),
    [slow, slower] = useState(false)
  const [system, refresh] = useState({ light: scheme.matches, plain: plain.matches })

  const accent = themes[config.brand]
  const theme = config.theme === 'auto' ? (system.light ? 'light' : 'dark') : config.theme
  const [signal, label] = theme === 'dark' ? [accent, accent] : lightInk[config.brand]
  const requestGlass = !system.plain && config.material !== 'solid' && !(slow && config.material === 'auto')
  const glass = nativeGlass && requestGlass
  const surface = useGlassMotion(glass && config.editor.motion)

  useEffect(() => {
    function change() {
      refresh({ light: scheme.matches, plain: plain.matches })
    }
    for (const q of [scheme, plain]) q.addEventListener('change', change)
    return () => {
      for (const q of [scheme, plain]) q.removeEventListener('change', change)
    }
  }, [])
  useEffect(() => {
    let live = true
    invoke('set_glass', { enabled: requestGlass }).then(
      (ok) => {
        if (live) applied(ok)
      },
      () => {
        if (live) applied(false)
      }
    )
    return () => {
      live = false
    }
  }, [requestGlass])
  useEffect(() => {
    if (!glass || config.material !== 'auto') return
    let count = 0,
      raf = 0
    function sample() {
      if (raf || document.hidden) return
      raf = requestAnimationFrame(() => {
        const start = performance.now()
        raf = requestAnimationFrame(() => {
          raf = 0
          if (document.hidden) return
          count = performance.now() - start > 55 ? count + 1 : 0
          if (count >= 3) slower(true)
        })
      })
    }
    window.addEventListener('pointerup', sample)
    return () => {
      cancelAnimationFrame(raf)
      window.removeEventListener('pointerup', sample)
    }
  }, [glass, config.material])

  return {
    accent,
    theme,
    signal,
    label,
    surface,
    nativeGlass,
    glass,
    resetPerformance: () => slower(false),
  }
}

function Updates({ version, pendingVersion }) {
  const { t, config, update, afterSave } = useHub()
  const [status, display] = useState(() => (pendingVersion ? { state: 'pending', version: pendingVersion } : {}))
  const labels = {
    checking: '正在检查更新…',
    current: '已是最新版本',
    pending: '{version} 已下载。请完全退出后重新打开，关闭设置仍会驻留托盘。',
    unpublished: '暂无正式版本',
    unavailable: '无法连接 GitHub，请稍后重试',
    rate_limited: 'GitHub 暂时限制了检查次数，请稍后再试',
    unwritable: '无法写入程序目录，请检查文件夹权限',
    location: '无法确认当前程序位置，请完整解压到本地文件夹',
    manifest_invalid: '更新清单校验失败，已保留当前版本',
    incomplete: '程序下载不完整，请稍后重试',
    stage_busy: '无法读取下载的程序，文件可能被占用，请稍后重试',
    launch_failed: '更新程序未能启动，请检查系统提示或手动下载便携包',
    invalid: '更新校验未通过，已保留当前版本',
    busy: '正在后台检查，请稍后重试',
  }
  async function check() {
    display({ state: 'checking' })
    try {
      display(await afterSave('check_updates'))
    } catch (code) {
      display({ state: Object.hasOwn(labels, code) ? code : 'unavailable' })
    }
  }
  const hint = labels[status.state] || '检查并下载 GitHub 上的最新正式版，下次启动生效'
  return (
    <Section title={t('版本更新')}>
      <Row label={t('自动更新')} mark="RefreshCw" hint={t('启动时及每 24 小时静默检查，不弹出提醒')}>
        <Toggle value={config.autoUpdate} label={t('自动更新')} change={(autoUpdate) => update({ autoUpdate })} />
      </Row>
      <Row label={'VoXnip ' + version} mark="Download" hint={<span role="status" data-update-state={status.state}>{t(hint).replace('{version}', status.version)}</span>} keywords={[t('检查更新'), 'GitHub']}>
        {status.state === 'pending' ?
          <button className="quiet" data-apply-update onClick={() => afterSave('settings_window', {op: 'quit'})}>{t('退出以更新')}</button> :
          <button className="quiet" data-check-update disabled={status.state === 'checking'} onClick={check}>{t('检查更新')}</button>}
      </Row>
    </Section>
  )
}

export function Appearance({ initial }) {
  const { t, config, update, say: notify, resetPerformance, replay } = useHub()
  const [boot, setBoot] = useState(initial.startup)
  const [saving, setSaving] = useState(false)
  async function setStartup(enable) {
    setSaving(true)
    try {
      setBoot(await invoke('set_startup', { enable }))
    } catch (e) {
      notify(String(e))
    } finally {
      setSaving(false)
    }
  }

  useEffect(() => {
    let live = true
    function focus() {
      invoke('startup_state').then(
        (value) => {
          if (live) setBoot(value)
        },
        () => {
          if (live) setBoot('unknown')
        }
      )
    }
    focus()
    window.addEventListener('focus', focus)
    return () => {
      live = false
      window.removeEventListener('focus', focus)
    }
  }, [])
  const choices = (key, title, mark, dict) => (
    <Row label={t(title)} mark={mark} keywords={Object.values(dict).map(t)}>
      <div className="segment" role="group" aria-label={t(title)}>
        {Object.entries(dict).map(([v, s]) => (
          <button
            key={v}
            aria-pressed={v === config[key]}
            onClick={() => {
              if (key === 'material') resetPerformance()
              update({ [key]: v })
            }}
          >
            {key === 'theme' && <I name={{ auto: 'Monitor', light: 'Sun', dark: 'Moon' }[v]} size={15} />}
            {t(s)}
          </button>
        ))}
      </div>
    </Row>
  )

  const status =
    boot === 'disabled' ? (
      <button onClick={() => invoke('open_startup_panel')}>{t('Windows 已停用，打开启动应用')}</button>
    ) : (
      t(
        { on: '已登记登录自启', different: '启动项指向另一个位置', unknown: '无法读取启动项' }[boot] ||
          '登录时在后台启动'
      )
    )

  return (
    <>
      <Section title={t('启动与运行')}>
        <Row label={t('登录后自动启动')} mark="start" hint={status}>
          <div inert={saving || boot === 'unknown' || boot === 'different' || undefined}>
            <Toggle
              value={boot === 'on' || boot === 'disabled'}
              label={t('登录后自动启动')}
              change={setStartup}
            />
          </div>
        </Row>
        <Row label={t('托盘菜单')} mark="tray" hint={t('关闭设置后仍可用快捷键或单击托盘图标截图')}>
          <kbd>{config.shortcut}</kbd>
        </Row>
        <Row label={t('入门教程')} mark="CircleHelp" keywords={['Codex', t('语音'), t('标注与工具栏')]}>
          <button className="quiet" data-replay onClick={replay}>
            {t('查看教程')}
          </button>
        </Row>
      </Section>
      <Section title={t('界面外观')}>
        {choices('theme', '明暗模式', 'theme', { auto: '跟随系统', light: '浅色', dark: '深色' })}
        <Row label={t('主题')} mark="Palette" hint={t('配色参考')} keywords={themeKeywords}>
          <Themes value={config.brand} change={(brand) => update({ brand })} />
        </Row>
        {choices('material', '界面材质', 'glass', { auto: '自动', glass: '液态玻璃', solid: '纯色' })}
        {choices('size', '界面尺寸', 'CaseSensitive', { compact: '紧凑', roomy: '宽松' })}
        <Row label={t('显示语言')} mark="Languages" keywords={Object.values(languages)}>
          <Select
            languagePicker
            label={t('显示语言')}
            value={config.language}
            change={(language) => update({ language })}
            items={{ ...languages, auto: t(languages.auto) + ' · ' + languages[initial.systemLanguage] }}
          />
        </Row>
      </Section>
      <Updates version={initial.version} pendingVersion={initial.pendingVersion} />
    </>
  )
}
