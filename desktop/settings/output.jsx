import React, { useState } from 'react'
import { I, useHub } from '../../prototype/settings'
import { Field, Row, Section } from './controls'
import { History } from './history'

function Folder({ defaultFolder }) {
  const { t, values, set, say, invoke } = useHub()
  const [draft, edit] = useState(null)
  const current = values.folder || defaultFolder
  async function choose() {
    try {
      const result = await invoke('choose_folder', { current })
      if (result) set('folder', result)
    } catch {
      say(t('无法选择保存目录'))
    }
  }
  function commit() {
    const next = draft.trim()
    if (next !== current) set('folder', next)
    edit(null)
  }
  const toggle = draft === null ? t('编辑路径') : t('确认')
  return (
    <div className="folder-edit">
      {draft === null ? (
        <button className="pick-folder" title={current} aria-label={t('选择文件夹')} onClick={choose}>
          <I name="FolderOpen" size={17} />
          <span>{current}</span>
        </button>
      ) : (
        <input
          autoFocus
          aria-label={t('保存位置')}
          value={draft}
          placeholder={defaultFolder}
          onFocus={(e) => e.target.select()}
          onChange={(e) => edit(e.target.value)}
          onKeyDown={(e) => {
            if (e.nativeEvent.isComposing) return
            if (e.key === 'Enter') commit()
            if (e.key === 'Escape') {
              e.stopPropagation()
              edit(null)
            }
          }}
          onBlur={commit}
        />
      )}
      <button
        className="edit-folder"
        aria-label={toggle}
        title={toggle}
        onMouseDown={(e) => e.preventDefault()}
        onClick={() => (draft === null ? edit(current) : commit())}
      >
        <I name={draft === null ? 'SquarePen' : 'Check'} size={16} />
      </button>
    </div>
  )
}

export function Output({ defaultFolder }) {
  const { t } = useHub()
  return (
    <>
      <Section title={t('复制与粘贴')}>
        <Field
          name="autoPaste"
          title="智能粘贴"
          icon="paste"
          hint="光标在原输入框时尝试粘贴，失败时保留剪贴板"
        />
      </Section>
      <History />
      <Section title={t('AI 助手协作')}>
        <Field
          name="agentText"
          title="给 AI 助手附上文字"
          icon="ClipboardPaste"
          hint="智能粘贴会附上可见的标注和说明或整理好的草稿，不会发送。"
        />
        <Field name="agentReplay" title="自动附上标注回放" icon="Clapperboard" hint="在 Codex 等助手中，完成标注后一起粘贴图片和回放" />
        <Field name="includeAudio" title="实况包含原声" icon="AudioLines" hint="启用后，实况文件会保留录音，即使改过转写文字" />
      </Section>
      <Section title={t('图片保存')}>
        <Field name="autoSave" title="完成时自动保存" icon="Save" hint="复制时同时保存一份 PNG" />
        <Row label={t('保存位置')} mark="FolderOpen">
          <Folder defaultFolder={defaultFolder} />
        </Row>
      </Section>
    </>
  )
}
