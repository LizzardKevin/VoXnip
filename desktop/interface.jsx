import React, { useEffect, useState } from 'react'
import { createRoot } from 'react-dom/client'
import { Context, I } from '../prototype/settings'
import { invoke, windowOp, usePreferences } from './settings/preferences'
import { Appearance, useAppearance } from './settings/appearance'
import { Shortcuts, useShortcutRecorder } from './settings/shortcuts'
import { Capture } from './settings/capture'
import { SearchField, SettingsPages, useSettingsSearch } from './settings/search'
import { Annotation, toolApi } from './settings/annotation'
import { Output } from './settings/output'
import { Components } from './settings/components'
import { PluginManager } from './settings/plugins'
import { AgentSettings, isAgent } from './settings/agent'
import { Tour } from './settings/tour'

const logo = document.querySelector('#logo').innerHTML
const icons = ICONS
function icon(name, size) {
  return `<svg width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round">${icons[name]}</svg>`
}

const corePages = [
  ['SlidersHorizontal', '常规与外观', Appearance],
  ['Keyboard', '快捷键与系统接管', Shortcuts],
  ['ScanLine', '截图与贴图', Capture],
  ['PencilRuler', '标注与工具栏', Annotation],
  ['Copy', '复制与保存', Output],
  ['Puzzle', '插件', Components],
]
const appRoot = createRoot(document.querySelector('#hub'))
const api = toolApi(icon)

function Panel({ initial }) {
  const [plugins, setPlugins] = useState(initial.plugins)
  const agent = plugins.find(isAgent)
  const pages = agent ? [...corePages, ['Sparkles', 'Agent 设置', AgentSettings]] : corePages
  const [current, to] = useState(corePages[0][1])
  const section = pages.findIndex(([, name]) => name === current)
  const [tour, showTour] = useState(!initial.settings.editor.tourDone)
  const prefs = usePreferences(initial)
  const { config, t, notice, update, patch, notify, operate, afterSave } = prefs
  const shortcuts = useShortcutRecorder(prefs)
  const search = useSettingsSearch(shortcuts.record >= 0)
  const { accent, theme, signal, label, surface, nativeGlass, glass, controls, resetPerformance } =
    useAppearance(config)
  useEffect(() => {
    windowOp('show')
    // WebView file drops belong to the dictionary. Never navigate to a dropped file.
    function keepSettings(e) {
      if (e.dataTransfer.types.includes('Files')) e.preventDefault()
    }
    window.addEventListener('dragover', keepSettings)
    window.addEventListener('drop', keepSettings)
    return () => {
      window.removeEventListener('dragover', keepSettings)
      window.removeEventListener('drop', keepSettings)
    }
  }, [])
  function remember(e) {
    if (tour || e.nativeEvent.isComposing || e.defaultPrevented) return
    if (shortcuts.record >= 0) shortcuts.remember(e)
    else if (e.key === 'Escape' && !e.repeat && !search.dismiss()) operate('close')
  }
  function navigate(index) {
    shortcuts.edit(-1)
    search.setQuery('')
    to(typeof index === 'number' ? pages[index][1] : index)
  }
  const drag = (e) => {
    if (e.button === 0 && !e.target.closest('button')) windowOp('drag')
  }
  return (
    <Context.Provider
      value={{
        icon,
        t,
        glass: glass && controls,
        theme,
        accent,
        api,
        invoke,
        terms: search.terms,
        config,
        update,
        resetPerformance,
        afterSave,
        replay: () => showTour(true),
        values: { ...config.editor, brand: config.brand },
        set: (name, v) => patch({ [name]: v }),
        patch,
        patchVoice: prefs.patchVoice,
        say: notify,
      }}
    >
      <div className="window-shell" data-theme={theme}>
        <div className={'window-content ' + (glass ? 'native-glass' : 'solid')}>
          <div
            className="settings-layout"
            ref={surface}
            data-size={config.size === 'compact' ? '紧凑' : '宽松'}
            data-motion={config.editor.motion}
            onKeyDown={remember}
            style={{ '--lime': accent, '--signal': label, '--icon-accent': signal, '--accent': accent }}
          >
            {tour && (
              <Tour
                finish={() => {
                  if (!config.editor.tourDone) patch({ tourDone: true })
                  showTour(false)
                }}
              />
            )}
            <svg width="0" height="0" aria-hidden="true" style={{ position: 'absolute' }}>
              <defs>
                <linearGradient id="icon-split" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="24" y2="24">
                  <stop offset="50%" stopColor="var(--ink-icon)" />
                  <stop offset="50%" stopColor="var(--icon-accent)" />
                </linearGradient>
              </defs>
            </svg>
            <aside className="side-rail">
              <div className="hub-name" onMouseDown={drag}>
                <span className="symbol" dangerouslySetInnerHTML={{ __html: logo }} />
              </div>
              <SearchField search={search} />
              <nav aria-label={t('设置分类')}>
                {pages.map(([mark, title], i) => (
                  <button
                    key={title}
                    aria-current={section === i && !search.active ? 'page' : undefined}
                    onClick={() => navigate(i)}
                  >
                    <I name={mark} />
                    {t(title)}
                  </button>
                ))}
              </nav>
              <div className="version">VoXnip · {initial.version}</div>
              <button className="exit" onClick={() => operate('quit')}>
                <I name="Power" size={16} />
                {t('退出截语')}
              </button>
            </aside>
            <div className="hub-content">
              <div className="hub-title" onMouseDown={drag}>
                <h1>{t(search.active ? '搜索结果' : pages[section][1])}</h1>
                <button title={t('最小化')} aria-label={t('最小化')} onClick={() => windowOp('minimize')}>
                  <I name="Minus" />
                </button>
                <button
                  data-close
                  aria-label={t('关闭设置')}
                  title={t('关闭设置')}
                  onClick={() => operate('close')}
                >
                  <I name="X" />
                </button>
              </div>

              <PluginManager plugins={plugins} lang={prefs.lang} navigate={navigate} onChange={(updated) => {
                if (current === 'Agent 设置' && !updated.some(isAgent)) navigate('插件')
                setPlugins(updated)
              }}>
                <SettingsPages titles={pages.map(([, title]) => t(title))} section={section} search={search}>
                  {pages.map(([, title, Page]) => (
                    <Page
                      key={title}
                      initial={initial}
                      agent={agent}
                      shortcuts={shortcuts}
                      defaultFolder={initial.defaultFolder}
                    />
                  ))}
                </SettingsPages>
              </PluginManager>
              <div className="hub-foot">
                <div role="status" className={'save-status ' + (notice ? 'error' : '')}>
                  {notice || (
                    <>
                      <I name="Info" size={16} />
                      {t(
                        section === 2 && !search.active
                          ? '拖动框选，双击或回车复制。右键或 Esc 取消。'
                          : !glass && config.material !== 'solid' && nativeGlass !== null
                            ? '已回退到纯色'
                            : '设置已生效'
                      )}
                    </>
                  )}
                </div>
                <div className="run-level">
                  <I name={initial.elevated ? 'ShieldCheck' : 'ShieldUser'} size={16} />
                  {t(initial.elevated == null ? '权限未知' : initial.elevated ? '管理员' : '普通用户')}
                </div>
                <button className="primary" onClick={() => operate('capture')}>
                  <I name="ScanLine" size={18} />
                  {t('开始截图')}
                </button>
              </div>
            </div>
          </div>
        </div>
      </div>
    </Context.Provider>
  )
}
invoke('preferences')
  .then((initial) => appRoot.render(<Panel initial={initial} />))
  .catch((error) => {
    appRoot.render(
      <div className="desktop-notice">
        {String(error)}
        <button onClick={() => windowOp('quit')}>退出</button>
      </div>
    )
    windowOp('show')
  })
