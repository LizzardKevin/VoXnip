import { useLayoutEffect, useRef } from 'react'
import { PRESS, stepSpring } from '../../prototype/vendor/liquid-glass/controls/glass/physics'

// Sample the upstream dynamics once. The compositor then interpolates at the
// display's own refresh rate, including when the settings page is mounting.
function springTiming(omega, zeta) {
  const points = []
  for (let frame = 0; frame < 24; frame++) {
    const spring = { x: 0, v: 0 }
    stepSpring(spring, 1, omega, zeta, frame / 60)
    points.push(spring.x.toFixed(4))
  }
  return 'linear(' + points.join(',') + ',1)'
}

export const pressTiming = springTiming(PRESS.omega, PRESS.zeta)
const travel = springTiming(23, 0.78)
const reduced = matchMedia('(prefers-reduced-motion:reduce)')

export function useGlassMotion(enabled) {
  const root = useRef(null)
  const previous = useRef(new WeakMap())
  useLayoutEffect(() => {
    const moving = enabled && !reduced.matches
    for (const button of root.current.querySelectorAll('nav [aria-current],.segment [aria-pressed=true]')) {
      const group = button.parentElement
      const last = previous.current.get(group)
      if (moving && last?.button === button) continue
      last?.animation?.cancel()
      let animation
      if (moving && last?.button.isConnected) {
        // Move just the curved plate. The text, hit areas and keyboard focus stay put.
        const dx = last.button.offsetLeft - button.offsetLeft
        const dy = last.button.offsetTop - button.offsetTop
        const scale = last.button.offsetWidth / button.offsetWidth
        animation = button.animate(
          { transform: [`translate(${dx}px,${dy}px) scaleX(${scale})`, 'translate(0,0) scaleX(1)'] },
          {
            duration: Math.min(320, 200 + Math.hypot(dx, dy) * 0.5),
            easing: travel,
            pseudoElement: '::before',
          }
        )
      }
      previous.current.set(group, { button, animation })
    }
  })
  return root
}
