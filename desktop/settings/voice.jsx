import React, { useEffect, useRef, useState } from 'react'
import { I, useHub } from '../../prototype/settings'
import { Field, Row, Section, Select } from './controls'
import { Dictionary } from './dictionary'

const languages = { auto: '自动识别', zh: '普通话', en: '英语', yue: '粤语', ja: '日语', ko: '韩语' }
const errors = {
  playback: '无法播放录音',
  silent: '没有检测到声音，请检查麦克风',
  busy: '正在录音，请先停止',
}

function Microphone() {
  const { t, invoke, values, patchVoice } = useHub()
  const { device } = values.voice
  const [devices, setDevices] = useState([])
  const [phase, setPhase] = useState('idle')
  const [level, setLevel] = useState(0)
  const [error, fail] = useState('')
  const test = useRef(null)
  useEffect(() => {
    let live = true
    function list() {
      invoke('voice_devices').then(
        (items) => live && setDevices(items),
        () => live && fail('无法使用麦克风')
      )
    }
    function cancel() {
      if (!test.current) return
      test.current = null
      invoke('voice_test_cancel')
      setPhase('idle')
      setLevel(0)
    }
    function visibility() {
      if (document.hidden) cancel()
    }
    list()
    window.addEventListener('pagehide', cancel)
    document.addEventListener('visibilitychange', visibility)
    navigator.mediaDevices?.addEventListener('devicechange', list)
    return () => {
      live = false
      window.removeEventListener('pagehide', cancel)
      document.removeEventListener('visibilitychange', visibility)
      navigator.mediaDevices?.removeEventListener('devicechange', list)
      cancel()
    }
  }, [])

  async function start(e) {
    e.currentTarget.closest('.micbox').scrollIntoView({ block: 'nearest' })
    const events = new window.__TAURI__.core.Channel()
    test.current = events
    fail('')
    setPhase('starting')
    events.onmessage = (message) => {
      if (test.current !== events) return
      setPhase((phase) => (phase === 'waiting' && message.phase === 'recording' ? phase : message.phase))
      setLevel(Math.round(message.level * 100))
    }
    try {
      await invoke('voice_test', { device, events })
    } catch (e) {
      if (test.current === events && e !== 'cancelled') fail(errors[e] || '无法使用麦克风')
    } finally {
      if (test.current === events) {
        test.current = null
        setPhase('idle')
        setLevel(0)
      }
    }
  }
  function stop() {
    const current = test.current
    setPhase('waiting')
    invoke('voice_test_stop').catch(() => {
      if (test.current === current) setPhase('recording')
    })
  }

  const items = Object.fromEntries([['', t('系统默认设备')], ...devices.map((d) => [d.id, d.name])])
  if (device && !Object.hasOwn(items, device)) items[device] = t('找不到所选麦克风')
  const label = {
    idle: '试录',
    starting: '正在处理…',
    recording: '停止录音',
    waiting: '等待回放',
    playing: '正在回放',
  }[phase]
  return (
    <div className="micbox" data-phase={phase}>
      <div>
        <Select
          label={t('麦克风')}
          value={device}
          disabled={phase !== 'idle'}
          items={items}
          change={(device) => {
            fail('')
            patchVoice({ device })
          }}
        />
        <button
          className={`micbutton${phase === 'recording' ? ' active' : ''}`}
          aria-label={t(label)}
          title={t(label)}
          data-mic-test
          disabled={phase !== 'idle' && phase !== 'recording'}
          onClick={phase === 'idle' ? start : stop}
        >
          {phase === 'playing' ? <I name="Volume2" size={17} /> : <i aria-hidden="true" />}
        </button>
      </div>
      <div
        className="meter"
        role="meter"
        aria-label={t('输入音量')}
        aria-valuemin="0"
        aria-valuemax="100"
        aria-valuenow={level}
      >
        {Array.from({ length: 30 }, (_, i) => (
          <i key={i} className={i < Math.round(level * 0.3) ? 'lit' : ''} />
        ))}
      </div>
      {error && <small role="alert">{t(error)}</small>}
    </div>
  )
}

export function VoiceSettings() {
  const { t, values, patchVoice } = useHub()
  const choices = Object.fromEntries(Object.entries(languages).map(([code, name]) => [code, t(name)]))
  return (
    <Section title={t('语音转写')}>
      <Row label={t('麦克风')} mark="Mic" hint={t('再次点击即可回放，最长试录 12 秒')} keywords={[t('试录')]}>
        <Microphone />
      </Row>
      <Row label={t('识别语言')} mark="Languages" keywords={Object.values(choices)}>
        <Select
          label={t('识别语言')}
          value={values.voice.language}
          items={choices}
          change={(language) => patchVoice({ language })}
        />
      </Row>
      <Field
        name="recordMode"
        title="录音方式"
        hint="仅用于整图说明的麦克风按钮"
        icon="MousePointerClick"
        items={{ toggle: '点击开始与结束', hold: '按住说话' }}
      />
      <Row
        label={t('专业词典')}
        mark="BookOpen"
        stacked
        keywords={[t('复制提示词'), t('拖入 .md 或 .txt 文件'), t('批量导入词汇')]}
      >
        <Dictionary />
      </Row>
    </Section>
  )
}
