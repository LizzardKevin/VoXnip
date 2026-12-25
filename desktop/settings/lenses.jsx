import React, { memo, useLayoutEffect, useRef, useState } from 'react'
import { useHub } from '../../prototype/settings'
import { scaleOptics } from '../../prototype/vendor/liquid-glass/controls/glass/draw'
import { pressedLens, saturate, sliderOptics } from '../../prototype/vendor/liquid-glass/controls/glass/physics'

// The two small Liquid Glass controls have fixed cross-sections. Store their
// displacement fields once, at 200%. The compositor samples the actual track
// under the pressed lens, so there are no per-control framebuffers or uploads.
function lensFilter(id, unit, rest, held, optics) {
  const { hx, hy, bevel, refract } = pressedLens(1, rest, held, 1, optics)
  const width = Math.round(2 * hx * unit)
  const height = Math.round(2 * hy * unit)
  const map = document.createElement('canvas')
  map.width = width * 2
  map.height = height * 2
  const ctx = map.getContext('2d')
  const pixels = ctx.createImageData(map.width, map.height)
  const span = hx - hy
  for (let j = 0; j < map.height; j++) {
    const y = (j + 0.5) * hy / height - hy
    for (let i = 0; i < map.width; i++) {
      const x = (i + 0.5) * hx / width - hx
      const dx = x - Math.max(-span, Math.min(span, x))
      const radius = Math.hypot(dx, y)
      // Blend a gentle central magnification into the kit's bevel refraction.
      const t = saturate(1 - (hy - radius) / (0.35 * bevel))
      const edge = (t * t * (3 - 2 * t)) ** 1.6
      const magnify = (1 - edge) * 0.12 / refract
      const index = (j * map.width + i) * 4
      pixels.data[index] = 127.5 * (1 - x * magnify - dx * edge / radius)
      pixels.data[index + 1] = 127.5 * (1 - y * magnify - y * edge / radius)
      pixels.data[index + 3] = 255
    }
  }
  ctx.putImageData(pixels, 0, 0)
  return (
    <filter id={id} x="0" y="0" width="100%" height="100%" colorInterpolationFilters="sRGB">
      <feImage href={map.toDataURL()} width={width} height={height} preserveAspectRatio="none" result="lens" />
      <feDisplacementMap in="SourceGraphic" in2="lens" scale={2 * refract * unit} xChannelSelector="R" yChannelSelector="G" />
    </filter>
  )
}

export const LensFilters = memo(function LensFilters() {
  const pressed = { w: 81 * 1.55, h: 51 * 1.55 }
  return (
    <>
      {lensFilter('switch-lens', 22 / 60, { w: 81, h: 51 }, pressed, {
        ...scaleOptics(sliderOptics, pressed.h / 120), refraction: 26,
      })}
      {lensFilter('range-lens', 0.25, { w: 132, h: 68 }, { w: 245, h: 120 }, sliderOptics)}
    </>
  )
})

function useLensDrag(glass, preview) {
  const drag = useRef(null)
  const [draft, show] = useState(null)
  function clear() {
    drag.current = null
    show(null)
    preview?.(null)
  }
  // Enabling system contrast replaces the captured element before it can
  // receive pointercancel. Discard its unconfirmed preview in the same frame.
  useLayoutEffect(() => {
    if (!glass && drag.current) clear()
  }, [glass])
  return [drag, draft, show, clear]
}

export function Toggle({ label, value, change }) {
  const { glass } = useHub()
  const [drag, position, move, clear] = useLensDrag(glass)
  const checked = value ? 1 : 0
  if (!glass) {
    return (
      <button aria-label={label} className="flat-switch" role="switch" aria-checked={value} onClick={() => change(!value)}>
        <i />
      </button>
    )
  }

  function down(e) {
    if (e.button !== 0 || drag.current) return
    e.currentTarget.setPointerCapture(e.pointerId)
    drag.current = { id: e.pointerId, start: e.clientX, moved: false, trail: [[e.clientX, e.timeStamp]] }
    move(checked)
  }

  function follow(e) {
    const d = drag.current
    if (d?.id !== e.pointerId) return
    const dx = e.clientX - d.start
    d.trail.push([e.clientX, e.timeStamp])
    while (d.trail.length > 2 && e.timeStamp - d.trail[0][1] > 80) d.trail.shift()
    if (!d.moved && Math.abs(dx) < 3) return
    d.moved = true
    move(saturate(checked + dx / 17))
  }

  function release(e) {
    const d = drag.current
    if (d?.id !== e.pointerId) return
    clear()
    if (e.type !== 'pointerup') return
    const [x, t] = d.trail[0]
    const dt = e.timeStamp - t
    const velocity = dt > 0 && dt <= 160 ? (e.clientX - x) / dt : 0
    const next = !d.moved ? !value : Math.abs(velocity) >= 0.11 ? velocity > 0 : checked + (e.clientX - d.start) / 17 > 0.5
    if (next !== value) change(next)
  }

  const at = position ?? checked
  return (
    <div className="kit-switch">
      <button
        aria-label={label}
        role="switch"
        aria-checked={value}
        data-held={position !== null || undefined}
        onPointerDown={down}
        onPointerMove={follow}
        onPointerUp={release}
        onPointerCancel={release}
        onLostPointerCapture={release}
        onClick={(e) => { if (!e.detail) change(!value) }}
      >
        <i className="lens-fill" style={{ opacity: at }} />
        <i className="lens-thumb" style={{ transform: 'translateX(' + (16.5 + at * 17) + 'px)' }} />
      </button>
    </div>
  )
}

export function Slider({ r, value, change, preview }) {
  const { glass, t } = useHub()
  const [min, max, unit] = r.opts
  const [drag, draft, show, clear] = useLensDrag(glass, preview)
  const current = draft ?? value
  const fraction = (current - min) / (max - min)

  // Keep the value, thumb and optional selection preview live. Saving on every
  // pointermove would rewrite the full preferences and rebuild the whole page.
  function seek(next) {
    const v = Math.round(min + saturate(next) * (max - min))
    if (drag.current.value === v) return
    drag.current.value = v
    show(v)
    preview?.(v)
  }
  function down(e) {
    if (e.button !== 0 || drag.current) return
    e.preventDefault()
    const input = e.currentTarget
    input.focus({ preventScroll: true })
    input.setPointerCapture(e.pointerId)
    const { left, width } = input.getBoundingClientRect()
    const x = e.clientX - left
    const knob = Math.max(16.5, Math.min(width - 16.5, width * fraction))
    const start = Math.abs(x - knob) <= 18.5 ? fraction : x / width
    drag.current = { id: e.pointerId, x: e.clientX, width, start }
    seek(start)
  }
  function follow(e) {
    const d = drag.current
    if (d?.id === e.pointerId) seek(d.start + (e.clientX - d.x) / d.width)
  }
  function release(e) {
    const d = drag.current
    if (d?.id !== e.pointerId) return
    clear()
    if (e.type === 'pointerup' && d.value !== value) change(d.value)
  }
  const input = {
    type: 'range', 'aria-label': r.label, min, max, value: current,
    onChange: (e) => { if (!drag.current) change(e.target.valueAsNumber) },
  }
  return (
    <div className="range-control">
      {glass ? (
        <div className="kit-range" data-held={draft !== null || undefined}>
          <i className="lens-track">
            <i className="lens-fill" style={{ transform: 'scaleX(' + fraction + ')' }} />
          </i>
          <i className="lens-thumb" style={{ transform: 'translateX(clamp(16.5px,' + fraction * 100 + '%,100% - 16.5px))' }} />
          <input
            {...input}
            role="slider"
            onPointerDown={down}
            onPointerMove={follow}
            onPointerUp={release}
            onPointerCancel={release}
            onLostPointerCapture={release}
          />
        </div>
      ) : (
        <input {...input} />
      )}
      <output>{current}{t(unit)}</output>
    </div>
  )
}
