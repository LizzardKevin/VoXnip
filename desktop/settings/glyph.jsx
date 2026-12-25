import React, { memo } from 'react'

const icons = ICONS
export function icon(name, size) {
  return `<svg width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round">${icons[name]}</svg>`
}

// Geometry is independent of settings. Keep the same SVG nodes when the
// page or pigment changes. The two strokes still follow the CSS theme.
export const Glyph = memo(function Glyph({ name, size = 19 }) {
  return <span className="glyph" aria-hidden="true" dangerouslySetInnerHTML={{ __html: icon(name, size) }} />
})
