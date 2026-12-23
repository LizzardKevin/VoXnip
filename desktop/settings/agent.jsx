import React, { createContext, useContext, useEffect, useLayoutEffect, useRef, useState } from 'react'
import { I, useHub } from '../../prototype/settings'
import { Row, Section } from './controls'
import { Dictionary } from './dictionary'
import { PluginOptions, SettingsSheet } from './plugin-settings'
import runtime from '../../plugins/qwen/runtime-terms.json'
import { modelLabels } from './model-labels'

export const Plugins = createContext(null)
export const isAgent = (p) => p.id === 'org.voxnip.qwen' && p.capability === 'compact'
  && p.format === 2 && p.protocol === 'agent-text/3' && p.official && p.signed && !p.development

const errors = {
  agentUnpublished: '暂未发布，请导入离线插件包',
  agentNetwork: '下载失败，请检查网络后重试',
  agentRateLimited: '下载繁忙，请稍后重试',
  agentInvalid: '签名验证失败，请核对公钥和插件来源',
  agentStorage: '操作失败，请检查可用空间和组件文件',
  versionConflict: '版本冲突，请选择更新的版本',
}

export function AgentInstaller() {
  const { t, invoke } = useHub()
  const { plugins, show, busy, setBusy } = useContext(Plugins)
  const [progress, report] = useState(null)
  const [error, problem] = useState('')
  async function fetch() {
    const events = new window.__TAURI__.core.Channel()
    events.onmessage = report
    report(0)
    problem('')
    setBusy(true)
    try {
      const preview = await invoke('fetch_agent', { events })
      if (!isAgent(preview.info)) throw 'agentInvalid'
      show({ step: 'preview', ...preview, previous: plugins.find((p) => p.id === preview.info.id) })
    } catch (e) {
      if (e !== 'cancelled') problem(errors[e] || '插件操作失败，请重试')
    } finally {
      setBusy(false)
      report(null)
    }
  }
  return (
    <Row label="VoXnip Agent" mark="Sparkles" keywords={['Qwen3.5', t('下载安装')]}
      hint={t(error || '内置本地推理引擎，约 23 MB · 文字与视觉模型另下载')}>
      {progress !== null ? (
        <>
          <progress value={progress} max="100" />
          <button className="quiet" onClick={() => invoke('cancel_agent_fetch')}>{t('取消')}</button>
        </>
      ) : (
        <button className="quiet" data-action="get-agent" disabled={busy} onClick={fetch}>
          <I name="Download" size={16} />{t(error ? '重试' : '下载安装')}
        </button>
      )}
    </Row>
  )
}

function RuntimeTerms({ model, localize }) {
  const { t } = useHub()
  const [open, show] = useState(false)
  const local = model.status === 'runtimeLocal'
  const action = local ? localize(modelLabels.use) : t('下载模型')
  return (
    <Row label="Qwen3.5-4B" mark="Sparkles" keywords={['llama.cpp', action, t('分析选区'), localize(runtime.title)]}
      hint={<span data-model-state={model.status}>{model.termsError ? localize(runtime.error)
        : local ? localize(modelLabels.found) : t(states.missing)}</span>}>
      <button className="quiet" data-model-use={local || undefined} data-model-download={!local || undefined}
        aria-haspopup="dialog" onClick={() => show(true)}>
        <I name={local ? 'Play' : 'Download'} size={15} />{action}
      </button>
      {open && (
        <SettingsSheet title={localize(modelLabels.title)} close={() => show(false)}>
          <p className="runtime-intro">{localize(runtime.intro)}</p>
          <div className="runtime-copy" role="region" aria-label={localize(runtime.title)} tabIndex={0}>
            <h3>{localize(runtime.title)}</h3>
            {localize(runtime.body).split('\n\n').map((p) => <p key={p}>{p}</p>)}
            <small>{runtime.files}{'\n'}{runtime.source}</small>
          </div>
          <div className="runtime-actions">
            <button className="quiet" data-runtime-defer onClick={() => show(false)}>{localize(runtime.skip)}</button>
            <button className="primary" data-runtime-accept onClick={() => model.run('acceptRuntime')}>
              {localize(local ? modelLabels.agreeUse : modelLabels.agreeDownload)}
            </button>
          </div>
        </SettingsSheet>
      )}
    </Row>
  )
}

const states = {
  runtimeTerms: true,
  runtimeLocal: true,
  missing: '文字 2.74 GB · 视觉 672 MB',
  storage: '无法写入模型目录',
  network: '下载失败，请检查网络后重试',
  corrupt: '模型校验失败，请重新下载',
  noSpace: '磁盘空间不足',
  ready: '文字和视觉模型已就绪',
  failed: '插件操作失败，请重试',
  busy: '正在处理…',
  downloading: '正在下载模型',
}

// Retain transfer progress when navigating to another settings page.
export function useAgentModel(agent) {
  const { invoke } = useHub()
  const [status, set] = useState('idle')
  const [termsError, setTermsError] = useState(false)
  const [progress, report] = useState(null)
  const request = useRef(0)
  const id = agent?.id
  useLayoutEffect(() => {
    request.current++
    report(null)
    setTermsError(false)
    set('idle')
  }, [id, agent?.enabled, agent?.active, agent?.version])
  async function run(op) {
    const serial = ++request.current
    setTermsError(false)
    const events = new window.__TAURI__.core.Channel()
    events.onmessage = (value) => {
      if (serial === request.current) report(value)
    }
    set(op === 'download' ? 'downloading' : 'busy')
    try {
      await invoke('model_action', { id, op, events })
      if (serial === request.current) set(op === 'cancel' ? 'idle' : 'ready')
    } catch (e) {
      if (serial !== request.current) return
      if (op === 'acceptRuntime') {
        if (e === 'termsStorage') {
          setTermsError(true)
          set(status)
          return
        }
        // Only the explicit download action can proceed to the network. A
        // local file that disappears during review needs a fresh user click.
        if (e === 'missing' && status === 'runtimeTerms') return run('download')
      }
      set(Object.hasOwn(states, e) ? e : 'failed')
    }
  }
  return { status, progress, run, termsError }
}

const diagnostics = {
  testing: '正在用例句测试精简，首次加载需要一些时间',
  passed: '精简测试通过',
  unchanged: '模型已运行，未生成可用的短句',
  runtime: '引擎启动失败，请重新安装 Agent',
  startup: '模型加载失败，请尝试仅使用处理器',
  inference: '推理中断，请尝试仅使用处理器',
  connection: '无法连接本机推理引擎',
  timeout: '推理超时，请尝试仅使用处理器',
  failed: '测试未完成，请检查模型和插件',
}

function CompactTest({ agent }) {
  const { t, invoke } = useHub()
  const [state, set] = useState(null)
  const enabled = agent.settingsValues.compact
  async function test() {
    set('testing')
    try {
      await invoke('model_action', { id: agent.id, op: 'test', events: new window.__TAURI__.core.Channel() })
      set('passed')
    } catch (e) {
      set(Object.hasOwn(diagnostics, e) ? e : 'failed')
    }
  }
  return (
    <Row label="Compact" mark="Minimize2" keywords={[t('测试精简')]}
      hint={<span role="status" data-diagnostic={state}>{t(!enabled ? '请先启用 Compact' : diagnostics[state] || '用固定例句检查模型能否正常精简')}</span>}>
      <button className="quiet" data-test-compact disabled={!enabled || state === 'testing'} onClick={test}>
        <I name="Play" size={15} />{t('测试精简')}
      </button>
    </Row>
  )
}

export function AgentSettings({ agent }) {
  const glossaries = ['termsCode', 'termsFrontend', 'termsComposition', 'termsDiagram']
  const { t, values, terms } = useHub()
  const { model, navigate, manage, localize, configure, busy } = useContext(Plugins)
  const { status, run, progress } = model
  const downloading = status === 'downloading'
  const percent = progress?.total ? Math.floor(progress.bytes * 100 / progress.total) : 0
  const active = agent.enabled && agent.active
  useEffect(() => {
    if (!terms.length && active && status === 'idle') run('status')
  }, [terms.length, status, active])
  const fields = (keys) => <PluginOptions info={agent} keys={keys} localize={localize} configure={configure} busy={busy} />
  return (
    <div className="agent-section">
      <Section title={t('本地模型')}>
        {!active ? (
          <Row label="VoXnip Agent" mark="Sparkles" hint={t(agent.enabled ? '已启用' : '已停用')}>
            <button className="quiet" disabled={busy} onClick={() => manage(agent, agent.enabled ? 'select' : 'enable')}>
              {t(agent.enabled ? '设为默认' : '启用')}
            </button>
          </Row>
        ) : status === 'runtimeTerms' || status === 'runtimeLocal' ? (
          <RuntimeTerms model={model} localize={localize} />
        ) : (
          <Row label="Qwen3.5-4B" mark="Sparkles" keywords={['llama.cpp', t('下载模型'), t('分析选区')]}
            hint={<span data-model-state={status} title={progress?.directory}>
              {t((downloading || status === 'busy') && progress?.checking ? '正在校验模型' : states[status] || '正在处理…')}
              {status !== 'ready' && progress && ' · ' + t('可用空间') + ' ' + (progress.free / 1e9).toFixed(1) + ' GB'}
              {downloading && progress?.speed > 0 && ' · ' + (progress.speed / 1e6).toFixed(1) + ' MB/s'}
            </span>}>
            {['missing', 'storage', 'network', 'failed', 'corrupt'].includes(status) && (
              <button className="quiet" data-model-download onClick={() => run('download')}>
                <I name="Download" size={15} />
                {t(percent > 0 && percent < 100 ? '继续下载' : status === 'missing' ? '下载模型' : '重试')}
              </button>
            )}
            {downloading ? (
              <>
                <progress max="100" value={percent} />
                <span>{percent}%</span>
                <button className="quiet" onClick={() => run('cancel')}>{t('取消')}</button>
              </>
            ) : (
              <button className="quiet" data-recheck-model disabled={status === 'busy'} onClick={() => run('status')}>
                <I name="RefreshCw" size={15} />{t('重新检测')}
              </button>
            )}
          </Row>
        )}
        {active && fields(['cpuOnly'])}
        {active && status === 'ready' && <CompactTest
          key={String(agent.settingsValues.cpuOnly) + String(agent.settingsValues.compact)} agent={agent} />}
      </Section>
      <Section title={t('文字处理')}>{fields(['compact', 'correct', 'language', 'minFont'])}</Section>
      {agent.settings.some((field) => glossaries.includes(field.key)) && (
        <Section title={t('预置专业词库')}>
          {fields(glossaries)}
          <Row label={t('项目词典')} stacked mark="BookOpen" hint={t('个人词典优先，项目词典其次，最后使用预置词库')}>
            <Dictionary project />
          </Row>
        </Section>
      )}
      <Section title={t('截图协作')}>
        <Row label={t('智能粘贴')} mark="ClipboardPaste" hint={t('只填入草稿，不会发送')}>
          <button className="quiet" onClick={() => navigate('复制与保存')}>
            {t(values.autoPaste ? '已启用' : '已停用')} <I name="SquarePen" size={14} />
          </button>
        </Row>
      </Section>
      <Section title={t('资源与隐私')}>
        {fields(['keepWarm'])}
        <Row label={t('仅在本机处理')} mark="ShieldCheck" hint={t('点击分析选区时，仅读取已遮挡的选区图片')} />
      </Section>
    </div>
  )
}
