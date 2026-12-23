import React, { useRef, useState } from 'react'
import { I, useHub } from '../../prototype/settings'

const invalid = '请使用有效的 .md 或 .txt 词典文件'
const limits = '最多 256 行，每行最多 128 个字符'
const example = 'GitHub\nVoXnip=沃克斯尼普|vo x nip'

async function mergeFiles(files, words) {
  const next = new Set(words)
  const utf8 = new TextDecoder('utf-8', { fatal: true })
  for (const file of files) {
    if (!/\.(md|txt)$/i.test(file.name) || file.size > 1024 * 1024) throw Error(invalid)
    const text = utf8.decode(await file.arrayBuffer())
    for (const raw of text.split(/\r\n?|\n/)) {
      const line = raw
        .trim()
        .replace(/^(?:[-*+]\s+|\d+[.)、]\s+)/, '')
        .replace(/^\*\*(.+)\*\*$/, '$1')
        .trim()
      if (!line || /^(?:#+\s|~~~|```)/.test(line)) continue
      const [word, aliases, extra] = line.split('=')
      if (
        extra != null ||
        /\p{Cc}/u.test(line) ||
        word.includes('|') ||
        !word.trim() ||
        aliases?.split('|').some((part) => !part.trim())
      )
        throw Error('词条格式有误，请检查等号和别名')
      next.add(line)
      if ([...line].length > 128 || next.size > 256) throw Error(limits)
    }
  }
  if (next.size === words.length) throw Error('没有可添加的新词')
  return [...next]
}

export function Dictionary({ project = false }) {
  const { t, values, patchVoice, set } = useHub()
  const words = project ? values.projectTerms || [] : values.voice.dictionary
  const replaceWords = dictionary => project ? set('projectTerms', dictionary) : patchVoice({ dictionary })
  const file = useRef(null)
  const [busy, wait] = useState(false)
  const [over, drag] = useState(false)
  const [expanded, expand] = useState(false)
  const [error, fail] = useState('')
  const [copied, copy] = useState(false)
  const [manual, show] = useState(false)
  const prompt = [
    t(
      '请从此项目提取语音识别词典，保留专名大小写，去重并排除密钥和个人信息。生成 UTF-8 的 terms.txt，每行一个词，可用等号和竖线列出常见误识别写法。不要加标题、序号或说明。'
    ),
    t(limits),
    example,
  ].join('\n')

  async function importWords(files) {
    drag(false)
    if (!files.length || busy) return
    wait(true)
    fail('')
    try {
      replaceWords(await mergeFiles(files, words))
    } catch (e) {
      fail(e instanceof TypeError || e instanceof DOMException ? invalid : e.message)
    } finally {
      wait(false)
    }
  }
  async function copyPrompt() {
    try {
      await navigator.clipboard.writeText(prompt)
      copy(true)
      show(false)
    } catch {
      show(true)
    }
  }

  return (
    <div className="dict voice-dict">
      <input
        type="file"
        ref={file}
        hidden
        multiple
        accept=".md,.txt"
        onChange={(e) => {
          importWords([...e.target.files])
          e.target.value = ''
        }}
      />
      <button
        className={'dropzone' + (over ? ' over' : '')}
        disabled={busy}
        onDragOver={(e) => {
          e.preventDefault()
          drag(true)
        }}
        onDragLeave={() => drag(false)}
        onDrop={(e) => {
          e.preventDefault()
          importWords([...e.dataTransfer.files])
        }}
        onClick={() => file.current.click()}
      >
        <I name="FileDown" size={23} />
        <span>
          {t('拖入 .md 或 .txt 文件')}
          <small>{t(limits)}</small>
        </span>
        <b>{t('选择文件')}</b>
      </button>
      {error && (
        <small role="alert" className="danger">
          {t(error)}
        </small>
      )}
      <div className="dictionary-help">
        <span>{words.length} / 256</span>
        <button className="quiet" onClick={copyPrompt} onBlur={() => copy(false)}>
          <I name={copied ? 'Check' : 'Copy'} size={16} />
          {t(copied ? '提示词已复制' : '复制提示词')}
        </button>
      </div>
      {manual && (
        <textarea
          autoFocus
          readOnly
          rows="4"
          aria-label={t('可手动选择文字复制')}
          value={prompt}
          onFocus={(e) => e.target.select()}
        />
      )}
      {!!words.length && (
        <div className="chips">
          {words.slice(0, expanded ? words.length : 8).map((word) => (
            <button
              key={word}
              disabled={busy}
              aria-label={t('移除') + ' ' + word}
              onClick={() => {
                fail('')
                replaceWords(words.filter((w) => w !== word))
              }}
            >
              {word}
              <I name="X" size={14} />
            </button>
          ))}
          {words.length > 8 && (
            <button onClick={() => expand(!expanded)}>{expanded ? '−' : '+' + (words.length - 8)}</button>
          )}
        </div>
      )}
    </div>
  )
}
