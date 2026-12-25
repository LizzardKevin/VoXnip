import React, { createContext, useContext, useEffect, useLayoutEffect, useRef, useState } from 'react'
import { useHub } from '../../prototype/settings'
import { Glyph as I } from './glyph'

const Parent = createContext('')
const normalize = (value) => value.normalize('NFKC').toLowerCase().replace(/\s+/g, '')

// Match the same translated labels and options the controls display. Include
// section and category names so users can search e.g. "贴图 缩放".
export function useMatches(...labels) {
  const { terms } = useHub()
  const parent = useContext(Parent)
  if (!terms.length) return true
  const text = normalize([parent, ...labels].filter((label) => typeof label === 'string').join(' '))
  return terms.every((term) => text.includes(term))
}

export function SearchScope({ title, children }) {
  const parent = useContext(Parent)
  return <Parent.Provider value={parent + ' ' + title}>{children}</Parent.Provider>
}

export function useSettingsSearch(recording) {
  const [query, setQuery] = useState('')
  const field = useRef(null)
  const terms = query.trim().split(/\s+/).map(normalize).filter(Boolean)
  useEffect(() => {
    function find(e) {
      if (
        recording ||
        e.isComposing ||
        e.defaultPrevented ||
        !e.ctrlKey ||
        e.shiftKey ||
        e.altKey ||
        e.code !== 'KeyF'
      )
        return
      e.preventDefault()
      field.current.focus()
      field.current.select()
    }
    window.addEventListener('keydown', find)
    return () => window.removeEventListener('keydown', find)
  }, [recording])

  function dismiss() {
    if (query) {
      setQuery('')
      field.current.focus()
    } else if (document.activeElement === field.current) {
      field.current.blur()
    } else return false
    return true
  }
  return { query, setQuery, terms, field, dismiss, active: terms.length > 0 }
}

export function SearchField({ search }) {
  const { t } = useHub()
  return (
    <div className="hub-search">
      <I name="Search" size={17} />
      <input
        ref={search.field}
        value={search.query}
        onChange={(e) => search.setQuery(e.target.value)}
        autoComplete="off"
        spellCheck={false}
        placeholder={t('搜索设置')}
        aria-label={t('搜索设置')}
      />
      {search.query ? (
        <button aria-label={t('清空搜索')} onClick={search.dismiss}>
          <I name="X" size={16} />
        </button>
      ) : (
        <kbd>Ctrl F</kbd>
      )}
    </div>
  )
}

export function SettingsPages({ titles, section, search, children }) {
  const { t } = useHub()
  const scroll = useRef(null)
  useLayoutEffect(() => {
    scroll.current.scrollTop = 0
  }, [section, search.query])
  return (
    <div ref={scroll} className="hub-scroll" data-search={search.active || undefined}>
      {React.Children.map(
        children,
        (page, index) =>
          (search.active || section === index) && <SearchScope title={titles[index]}>{page}</SearchScope>
      )}
      {search.active && (
        <div className="no-hits" role="status">
          <I name="Search" size={30} />
          {t('没有找到匹配项')}
          <button className="quiet" onClick={search.dismiss}>
            {t('返回全部设置')}
          </button>
        </div>
      )}
    </div>
  )
}
