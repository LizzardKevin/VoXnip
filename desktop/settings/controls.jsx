import React from 'react'
import { Diagram, I, useHub } from '../../prototype/settings'
import { Slider, Toggle } from './lenses'
import { SearchScope, useMatches } from './search'

export function Row({ label, mark, hint, children, stacked = false, keywords = [] }) {
  const matches = useMatches(label, hint, ...keywords)
  if (!matches) return null
  return (
    <div className={'hub-row' + (stacked ? ' stacked' : '')}>
      <Diagram name={mark} />
      <div className="row-name">
        {label}
        {hint && <small>{hint}</small>}
      </div>
      <div className="row-control">{children}</div>
    </div>
  )
}

export function Section({ title, children }) {
  return (
    <section className="hub-section">
      <h2>{title}</h2>
      <SearchScope title={title}>{children}</SearchScope>
    </section>
  )
}

function makeRoomBelow(e) {
  if (e.target.tagName !== 'OPTION') return
  const menu = e.currentTarget
  const scroller = menu.closest('.plugin-body, .hub-scroll')
  if (!scroller) return
  const height = Array.from(menu.options).reduce((sum, item) => sum + item.getBoundingClientRect().height, 0)
  const field = menu.getBoundingClientRect()
  const bounds = scroller.getBoundingClientRect()
  const overflow = field.bottom + height + 30 - Math.min(bounds.bottom, innerHeight)
  if (overflow > 0) scroller.scrollTop += Math.min(overflow, Math.max(0, field.top - bounds.top - 8))
}

export function Select({ label, value, items, change, disabled, languagePicker = false }) {
  return (
    <div className={languagePicker ? 'menu-select language-select' : 'menu-select'}>
      <select
        aria-label={label}
        title={items[value]}
        value={value}
        disabled={disabled}
        onChange={(e) => change(e.target.value)}
        onFocus={makeRoomBelow}
        onKeyDown={(e) => {
          if (e.key === 'Escape' && e.target.tagName === 'OPTION') e.stopPropagation()
        }}
      >
        <button type="button"><selectedcontent /></button>
        {Object.entries(items).map(([key, text]) => (
          <option key={key} value={key}>
            {text}
          </option>
        ))}
      </select>
      <I name="ChevronDown" size={16} />
    </div>
  )
}

// The same section controls serve pinned images and the live capture surface.
export function Field({ name, title, icon, range, items, hint }) {
  const { t, values, set } = useHub()
  const label = t(title)
  const value = values[name]
  const change = (v) => set(name, v)
  return (
    <Row label={label} mark={icon} hint={hint && t(hint)} keywords={items && Object.values(items).map(t)}>
      {range ? (
        <Slider r={{ label, opts: range }} value={value} change={change} />
      ) : items ? (
        <Select
          label={label}
          items={Object.fromEntries(Object.entries(items).map(([k, s]) => [k, t(s)]))}
          value={value}
          change={change}
        />
      ) : (
        <Toggle label={label} value={value} change={change} />
      )}
    </Row>
  )
}

// Window and system preferences live one level above editor settings.
export function WindowToggle({ name, title, mark, hint }) {
  const { config, t, update } = useHub()
  return (
    <Row label={t(title)} mark={mark} hint={hint && t(hint)}>
      <Toggle label={t(title)} value={config[name]} change={(v) => update({ [name]: v })} />
    </Row>
  )
}
