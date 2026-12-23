import React, { useLayoutEffect, useRef, useState } from 'react'
import { I, useHub } from '../../prototype/settings'

export function Tour({ finish }) {
  const { config, t, values } = useHub()
  const [next, advance] = useState(false)
  const dialog = useRef(null)
  useLayoutEffect(() => {
    const node = dialog.current
    node.showModal()
    node.querySelector('.primary').focus()
    return () => node.close()
  }, [])
  const steps = next
    ? [
        [
          'Mic',
          values.recordMode === 'hold'
            ? '按住麦克风录整图说明。右键可打字或导入 WAV。'
            : '点麦克风录整图说明，再点停止。右键可打字或导入 WAV。',
        ],
        [
          'ClipboardPaste',
          '先点 Codex 输入框再截图。点播放预览标注，点「实况」把图片、回放和说明放入草稿。',
        ],
        ['Copy', 'Ctrl+C 只复制，不会粘贴或发送。'],
      ]
    : [
        [
          'ScanLine',
          values.snap === 'off' ? '按 {key}，拖动框选。' : values.autoSnap ? '按 {key}，单击吸附或拖动框选。' : '按 {key}，拖动框选。按住 Alt 可吸附窗口。',
        ],
        ['CountVoice', '长按序号或画笔，选择文字或语音标注。语音需先在插件里安装 SenseVoice。'],
        ['Type', '打字时按回车换行，按 Esc 结束输入。'],
      ]
  return (
    <dialog
      className="tour"
      aria-labelledby="tour-title"
      ref={dialog}
      onCancel={finish}
      onKeyDown={(e) => {
        if (e.ctrlKey && !e.shiftKey && !e.altKey && e.code === 'KeyF' && !e.nativeEvent.isComposing) {
          dialog.current.close()
          finish()
        }
      }}
    >
      <div className="tour-scene" aria-hidden="true">
        <div className="tour-frame">
          {next && <span className="tour-badge">1</span>}
          <div className="tour-tools">
            {(next ? ['CountVoice', 'Mic', 'ClipboardPaste'] : ['ScanLine', 'Pencil', 'Circle1']).map(
              (name) => (
                <I key={name} name={name} size={21} />
              )
            )}
          </div>
        </div>
      </div>
      <div className="tour-copy" aria-live="polite">
        <h2 id="tour-title">{t(next ? '把图和说明带回 Codex' : '截图与标注')}</h2>
        {steps.map(([icon, text]) => (
          <p key={icon}>
            <I name={icon} size={20} />
            <span>{t(text).replace('{key}', config.shortcut)}</span>
          </p>
        ))}
      </div>
      <div className="tour-actions">
        <button onClick={next ? () => advance(false) : finish}>{t(next ? '上一步' : '跳过')}</button>
        <button className="primary" onClick={next ? finish : () => advance(true)}>
          {t(next ? '完成' : '下一步')}
          <I name={next ? 'Check' : 'ArrowRight'} size={16} />
        </button>
      </div>
    </dialog>
  )
}
