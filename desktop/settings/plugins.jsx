import React, { useContext, useLayoutEffect, useRef, useState } from 'react'
import { I, useHub } from '../../prototype/settings'
import { Row, Section } from './controls'
import { isAgent, Plugins, useAgentModel } from './agent'
import { Market } from './market'
import { PluginOptions, SettingsButton } from './plugin-settings'

const catalog = {
  palette: ['生成色卡','Palette','预览后可复制或保存 PNG，色块仅标注色号','Palette HEX PNG'],
  table: ['提取表格','Table2','复制后粘贴到表格软件，核对数字与空单元格','Excel TSV'],
  recognition: ['文字、手写与二维码识别', 'ScanText', '拖动选择高亮文字，按 Ctrl+C 复制', 'OCR QR F2'],
  translate: ['选区翻译', 'Languages', '翻译需要启用 Agent 并下载本机模型'],
  redact: ['智能脱敏', 'Layers', '单击切换遮挡区域，确认前请检查遗漏'],
  stitch: ['图片拼接', 'GalleryVerticalEnd', '在截图历史中调序、预览并导出'],
  selection: ['选区处理', 'ScanText', '遮挡后的选区图片'],
  handwriting: ['画笔手写识别', 'Pencil', '识别后提示', 'F2'],
  ocr: ['图片文字识别', 'ScanText', '拖动选择高亮文字，按 Ctrl+C 复制', 'OCR'],
  qr: ['二维码识别', 'QrCode', '读取二维码内容，不会自动打开链接', 'QR'],
  scroll: ['长截图', 'GalleryVerticalEnd', '框选后向下滚动，拼成一张长图'],
  compact: ['文字精简', 'Sparkles', '仅在本机处理', 'Compact'],
  pinPlus: ['贴图增强', 'Layers', '右击贴图，调整透明度或开启鼠标穿透'],
}
const access = {
  'agent.translate': '使用本机 Agent 翻译识别出的文字',
  'history.images': '在历史中选中的图片',
  'ink.strokes': '手写笔迹',
  'selection.text': '仅选中的文字和位置',
  'selection.image': '遮挡后的选区图片',
  'screen.region': '滚动时的屏幕选区',
  'annotation.text': '当前标注和说明文字',
  'pin.window': '当前贴图窗口',
}
const errors = {
  invalid: '插件包无效或文件已损坏',
  invalidSignature: '签名验证失败，请核对公钥和插件来源',
  invalidKey: '公钥格式错误，请检查后重试',
  publisherMismatch: '发布者身份不符，无法安装',
  changed: '文件已更改，请重新导入',
  versionConflict: '版本冲突，请选择更新的版本',
  incompatible: '插件与当前系统或截语版本不兼容',
  tooLarge: '插件包或解压后的文件过大',
  occupied: '组件文件被占用或已更改',
  unavailable: '插件不可用，请重新导入',
  disabled: '请先启用插件',
}

function unverified(info) {
  return !info.signed && !(info.id === 'legacy:handwriting' && info.official)
}

function source(info) {
  if (unverified(info)) return '来源未验证'
  if (!info.signed) return '旧版文件已核验'
  if (info.development) return '测试签名'
  return info.official ? '官方插件' : '社区插件'
}

export function PluginManager({ plugins, onChange, lang, navigate, children }) {
  const { afterSave, t } = useHub()
  const model = useAgentModel(plugins.find(isAgent))
  const [busy, setBusy] = useState(false)
  const [dialog, show] = useState(null)
  const localize = (label) => label[lang] || label.en
  const nameOf = (info) => localize(info.name) || info.id
  const message = (code) => t(errors[code] || '插件操作失败，请重试')

  async function inspect(target = {}, key = null) {
    setBusy(true)
    try {
      const preview = await afterSave('inspect_plugin', { key })
      if (!preview) return
      const { info } = preview
      if (
        (target.id && info.id !== target.id) ||
        (target.capability && info.capability !== target.capability)
      ) {
        show({ step: 'error', error: t('请选择对应的插件文件') })
        return
      }
      const previous = plugins.find((item) => item.id === info.id)
      show({ step: 'preview', ...preview, previous })
    } catch (e) {
      if (e === 'unknownPublisher') show({ step: 'key', target })
      else if (key && (e === 'invalidKey' || e === 'invalidSignature')) {
        show({ step: 'key', target, error: message(e) })
      } else show({ step: 'error', error: message(e) })
    } finally {
      setBusy(false)
    }
  }

  async function apply(command, args) {
    setBusy(true)
    try {
      onChange(await afterSave(command, args))
      show(null)
    } catch (e) {
      show({ step: 'error', error: message(e) })
    } finally {
      setBusy(false)
    }
  }

  async function configure(id, values) {
    setBusy(true)
    try {
      onChange(await afterSave('configure_plugin', { id, values }))
    } finally {
      setBusy(false)
    }
  }

  const manage = (info, op) => apply('manage_plugin', { id: info.id, op })
  const install = (digest) => apply('confirm_plugin', { digest })
  return (
    <Plugins.Provider value={{ plugins, busy, inspect, manage, install, nameOf, show, localize, configure, navigate, model, setBusy }}>
      {children}
      {dialog && <PluginDialog state={dialog} />}
    </Plugins.Provider>
  )
}

function ImportButton() {
  const { t } = useHub()
  const { busy, inspect } = useContext(Plugins)
  return (
    <button
      className="quiet"
      disabled={busy}
      data-action="import"
      data-plugin="all"
      onClick={() => inspect()}
    >
      <I name="FileDown" size={16} />
      {t('导入插件')}
    </button>
  )
}

export function PluginList({ children, availableNames = [] }) {
  const { t } = useHub()
  const { plugins } = useContext(Plugins)
  return (
    <><Market/><Section title={t('截图与标注')}>
      <Row
        label={t('本地插件')}
        mark="Puzzle"
        hint={t('选择 .vxplugin 文件安装或更新')}
        keywords={[t('导入插件'), 'vxplugin', t('添加组件'), ...availableNames]}
      >
        {children}
        <ImportButton />
      </Row>
      {plugins.map((info) => <ProviderRow key={info.id} info={info} />)}
    </Section></>
  )
}

function ProviderRow({ info }) {
  const { t } = useHub()
  const { plugins, busy, manage, nameOf, show, localize, configure, navigate } = useContext(Plugins)
  const [title, mark, hint, key] = catalog[info.capability]
  const name = nameOf(info)
  const duplicate = plugins.some((p) => p.id !== info.id && nameOf(p) === name)
  const obsolete = info.id === 'org.voxnip.qwen' && !isAgent(info)
  const toggle = info.enabled ? '停用' : '启用'
  const status = t(info.active ? '默认使用' : info.enabled ? '已启用' : '已停用')
  const origin = source(info)
  const details = (
    <>
      {duplicate && (
        <>
          <bdi>{info.id}</bdi> ·{' '}
        </>
      )}
      {name !== t(title) && t(title) + ' · '}
      <span className={unverified(info) ? 'plugin-warning' : undefined}>{t(origin)}</span>
      {' · '}
      {status}
      {info.capability === 'translate' && !plugins.some((p) => isAgent(p) && p.enabled) && <> · {t(hint)}</>}
    </>
  )
  return (
    <Row
      label={
        <>
          <bdi>{name}</bdi> <span className="plugin-version">{info.version}</span>
        </>
      }
      mark={mark}
      hint={details}
      keywords={[
        key,
        name,
        info.publisher,
        info.id,
        status,
        t(origin),
        t(title),
        t(hint),
        ...(isAgent(info) ? [] : (info.settings || []).map((field) => localize(field.label))),
        t(toggle),
        info.enabled && !info.active && t('设为默认'),
        info.canRollback && t('回退'),
        t('管理'),
        t('卸载'),
        t('更新'),
      ]}
    >
      <div
        className="plugin-controls"
        role="group"
        aria-label={duplicate ? name + ' · ' + info.id : name}
        data-plugin={info.capability}
        data-id={info.id}
      >
        {isAgent(info) ? (
          <button className="quiet" data-action="agent" onClick={() => navigate('Agent 设置')}>
            <I name="Sparkles" size={16} />{t('打开 Agent 设置')}
          </button>
        ) : !obsolete && (info.settings?.length > 0 || (info.format === 1 && info.capability === 'handwriting')) && (
          <SettingsButton title={name}>
            <PluginOptions info={info} localize={localize} configure={configure} busy={busy} />
          </SettingsButton>
        )}
        {info.enabled && !info.active && (
          <button
            className="quiet"
            data-action="select"
            disabled={busy}
            onClick={() => manage(info, 'select')}
          >
            {t('设为默认')}
          </button>
        )}
        {!obsolete && <button
          className="quiet"
          data-action={info.enabled ? 'disable' : 'enable'}
          disabled={busy}
          onClick={() => manage(info, info.enabled ? 'disable' : 'enable')}
        >
          {t(toggle)}
        </button>}
        <button
          className="quiet"
          data-action="manage"
          disabled={busy}
          onClick={() => show({ step: 'manage', info })}
        >
          {t('管理')}
        </button>
      </div>
    </Row>
  )
}

function Details({ info, previous }) {
  const { t } = useHub()
  const { nameOf } = useContext(Plugins)
  const origin = source(info)
  const warning = unverified(info)
  return (
    <>
      <div className="plugin-heading">
        <I name={catalog[info.capability][1]} size={24} />
        <div>
          <bdi>{nameOf(info)}</bdi>
          <small>{info.id}</small>
        </div>
      </div>
      <dl>
        <dt>{t('来源')}</dt>
        <dd className={warning ? 'plugin-warning' : 'plugin-source'}>
          <I name={warning || info.development ? 'Info' : 'ShieldCheck'} size={16} />
          {t(origin)}
          {warning ? ' · ' + t('未签名') : info.signed ? ' · ' + t('签名已验证') : ''}
        </dd>
        <dt>{t('发布者')}</dt>
        <dd>
          <bdi>{info.publisher}</bdi>
        </dd>
        <dt>{t('版本')}</dt>
        <dd>
          {previous && previous.version !== info.version && previous.version + ' → '}
          {info.version}
        </dd>
        <dt>{t('功能')}</dt>
        <dd>{t(catalog[info.capability][0])}</dd>
        <dt>{t('声明的访问')}</dt>
        <dd>{info.access.map((item) => t(access[item] || item)).join(', ')}</dd>
        <dt>{t(info.signed ? '公钥指纹' : '文件指纹')}</dt>
        <dd className="plugin-hash">{info.fingerprint}</dd>
      </dl>
      <p className={warning ? 'plugin-warning' : undefined}>
        {t('截语无法限制本机程序的访问范围。请只安装你信任的插件。')}
      </p>
    </>
  )
}

function PluginDialog({ state }) {
  const { t } = useHub()
  const { inspect, manage, install, show, busy, nameOf } = useContext(Plugins)
  const { step, info, previous, digest, error } = state
  const [key, setKey] = useState('')
  const dialog = useRef(null)
  const cancel = () => show(null)
  const action = previous ? '更新' : '安装'
  const sameRelease = previous && previous.version === info.version && previous.format === info.format && previous.protocol === info.protocol
  const titles = {
    key: '核对发布者公钥',
    error: '插件',
    preview: previous ? '更新插件' : '安装插件',
    risk: '来源未验证',
    manage: '插件管理',
    uninstall: '卸载插件',
    rollback: '回退到上一版本',
  }
  useLayoutEffect(() => {
    const node = dialog.current
    node.showModal()
    return () => node.close()
  }, [])
  useLayoutEffect(() => {
    dialog.current.querySelector('input, [data-action="cancel"]').focus()
  }, [step, error])

  function confirm() {
    if (step === 'key') return inspect(state.target, key.trim())
    if (step === 'preview' && unverified(info)) return show({ ...state, step: 'risk' })
    if (step === 'preview' || step === 'risk') return install(digest)
    return manage(info, step)
  }
  return (
    <dialog
      className="plugin-dialog"
      ref={dialog}
      aria-labelledby="plugin-title"
      onKeyDown={(e) => e.stopPropagation()}
      onCancel={(e) => {
        e.preventDefault()
        if (!busy) cancel()
      }}
    >
      <h2 id="plugin-title" className={step === 'risk' ? 'plugin-warning' : undefined}>
        {t(titles[step])}
      </h2>
      <div className="plugin-body" key={'body-' + step}>
        {step === 'key' && (
          <>
            <p>{t('请通过其他可信渠道核对发布者公钥，再粘贴到这里。')}</p>
            <input
              className="short-input"
              aria-label={t('发布者公钥')}
              placeholder="Base64"
              autoComplete="off"
              spellCheck={false}
              value={key}
              disabled={busy}
              onChange={(e) => setKey(e.target.value)}
            />
          </>
        )}
        {error && (
          <p role="alert" className="plugin-warning">
            {error}
          </p>
        )}
        {(step === 'manage' || step === 'preview') && <Details info={info} previous={previous} />}
        {step === 'risk' && (
          <p>
            <bdi>{nameOf(info)}</bdi> · {info.version}
            <br />
            {t('此插件未签名，可能访问文件或网络。确定要继续吗？')}
          </p>
        )}
        {(step === 'uninstall' || step === 'rollback') && (
          <p>
            <bdi>{nameOf(info)}</bdi> · {info.version}
            <br />
            {t(step === 'uninstall' ? '将移除此插件及其专属设置。' : '将移除当前版本，恢复上一版本。')}
          </p>
        )}
      </div>
      <div className="plugin-footer" key={step}>
        <button className="quiet" data-action="cancel" disabled={busy} onClick={cancel}>
          {t('取消')}
        </button>
        {step === 'manage' ? (
          <>
            <button
              className="quiet danger"
              disabled={busy}
              data-action="uninstall"
              onClick={() => show({ step: 'uninstall', info })}
            >
              {t('卸载')}
            </button>
            {info.canRollback && (
              <button
                className="quiet"
                disabled={busy}
                data-action="rollback"
                onClick={() => show({ step: 'rollback', info })}
              >
                {t('回退')}
              </button>
            )}
            <button
              className="quiet"
              disabled={busy}
              data-action="update"
              onClick={() => inspect({ id: info.id })}
            >
              {t('更新')}
            </button>
          </>
        ) : (
          step !== 'error' && (
            <button
              className={step === 'risk' || step === 'uninstall' ? 'quiet danger' : 'primary'}
              data-action={step}
              onClick={confirm}
              disabled={
                busy ||
                (step === 'key' && !key.trim()) ||
                (step === 'preview' && sameRelease)
              }
            >
              {t(
                {
                  key: '验证签名',
                  preview: sameRelease ? '已安装' : action,
                  risk: previous ? '仍要更新' : '仍要安装',
                  uninstall: '确认卸载',
                  rollback: '回退',
                }[step]
              )}
            </button>
          )
        )}
      </div>
    </dialog>
  )
}
