import React, { useEffect, useState } from 'react'
import { I, useHub } from '../../prototype/settings'
import { Row, Section } from './controls'
import { useMatches } from './search'
import { PluginList } from './plugins'
import { VoiceSettings } from './voice'
import { SettingsButton, SettingsSheet } from './plugin-settings'

export function Components({ defaultFolder }) {
  const { t } = useHub()
  const speech = [
    t('离线语音'), 'SenseVoice', t('离线导入'), t('安装'), t('卸载'),
    t('语音转写'), t('识别语言'), t('录音方式'), t('麦克风'), t('专业词典'), t('试录'),
  ]
  const relevant = useMatches(...speech, t('添加组件'))
  return relevant
    ? <Manager defaultFolder={defaultFolder} speech={speech} />
    : <PluginList />
}

function Manager({ defaultFolder, speech }) {
  const { t, invoke, afterSave, say } = useHub()
  const [state, setState] = useState(null)
  const [op, change] = useState('')
  const [check, refresh] = useState(0)
  const [confirm, ask] = useState(false)
  const [adding, add] = useState(false)
  const busy = !!op || state?.busy

  useEffect(() => {
    let active = true,
      timer
    afterSave('components').then(
      (data) => {
        if (!active) return
        setState(data)
        if (data.busy) timer = setTimeout(() => refresh((n) => n + 1), 1500)
      },
      () => {
        if (active) say(t('操作失败，请检查可用空间和组件文件'))
      }
    )
    return () => {
      active = false
      clearTimeout(timer)
    }
  }, [check])

  async function manage(action) {
    ask(false)
    change(action)
    try {
      const folder = action === 'import' ? await invoke('choose_folder', { current: defaultFolder }) : null
      if (action !== 'import' || folder) {
        await invoke('change_voice', { op: action, folder })
        add(false)
      }
    } catch (e) {
      if (e !== 'cancelled')
        say(t(e === 'occupied' ? '组件文件被占用或已更改' : '操作失败，请检查可用空间和组件文件'))
    } finally {
      change('')
      refresh((n) => n + 1)
    }
  }
  const hint = confirm
    ? '只移除本机的语音组件'
    : busy || !state
      ? '正在处理…'
      : state.voice
        ? '离线转写，自动识别中、英、粤、日、韩语'
        : '下载约 181 MB，安装后约 263 MB'
  const speechRow = (
    <Row label="SenseVoice" mark="wave" hint={t(hint)} keywords={speech}>
      {busy ? (op === 'install' || state?.busy) && (
        <button className="quiet" onClick={() => invoke('change_voice', { op: 'cancel', folder: null })}>
          {t('取消')}
        </button>
      ) : state?.voice ? (
        confirm ? (
          <>
            <button className="quiet" onClick={() => ask(false)}>{t('取消')}</button>
            <button className="quiet danger" data-voice="confirm" onClick={() => manage('uninstall')}>
              {t('确认卸载')}
            </button>
          </>
        ) : (
          <>
            <SettingsButton title="SenseVoice"><VoiceSettings /></SettingsButton>
            <button className="quiet" data-voice="uninstall" onClick={() => ask(true)}>{t('卸载')}</button>
          </>
        )
      ) : (
        <>
          <button className="quiet" data-voice="import" onClick={() => manage('import')}>{t('离线导入')}</button>
          <button className="quiet" data-voice="install" onClick={() => manage('install')}>
            <I name="Download" size={15} />{t('安装')}
          </button>
        </>
      )}
    </Row>
  )
  const available = state && !state.voice
  return (
    <>
      <PluginList availableNames={available ? ['SenseVoice'] : []}>
        {available && (
          <button className="quiet" data-action="components" onClick={() => add(true)}>
            <I name="Plus" size={15} />{t('添加组件')}
          </button>
        )}
      </PluginList>
      {adding && available && (
        <SettingsSheet title={t('添加组件')} close={() => add(false)}>
          {speechRow}
        </SettingsSheet>
      )}
      {(state?.voice || (state?.busy && !adding)) && <Section title={t('离线语音')}>{speechRow}</Section>}
    </>
  )
}
