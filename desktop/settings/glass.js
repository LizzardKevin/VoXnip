import { useLayoutEffect, useRef } from 'react'
import { stepSpring } from '../../prototype/vendor/liquid-glass/controls/glass/physics'

// Animate the lens on its own. Text, tab order and click targets stay put.
// Reuse the upstream spring, with more damping for longer distances.
const travel = []
for (let frame = 0; frame <= 24; frame++) {
  const spring = { x: 1, v: 0 }
  stepSpring(spring, 0, 23, 0.78, frame / 60)
  travel.push(frame === 24 ? 0 : spring.x)
}

const reduced = matchMedia('(prefers-reduced-motion:reduce)')
export function useGlassMotion(enabled) {
  const root = useRef(null)
  const previous = useRef(new WeakMap())
  useLayoutEffect(() => {
    if (!enabled) return
    const node = root.current
    let hot
    function leave() {
      hot?.style.removeProperty('--beam')
      hot = null
    }
    function move(event) {
      if (reduced.matches) return
      const target = event.target.closest('button,.menu-select,.slot')
      if (hot !== target) leave()
      if (!target || target.disabled) return
      hot = target
      const box = hot.getBoundingClientRect()
      hot.style.setProperty('--beam', Math.round(event.clientX - box.left) + 'px')
    }
    node.addEventListener('pointermove', move)
    node.addEventListener('pointerleave', leave)
    return () => {
      leave()
      node.removeEventListener('pointermove', move)
      node.removeEventListener('pointerleave', leave)
    }
  }, [enabled])

  useLayoutEffect(() => {
    for (const button of root.current.querySelectorAll('nav [aria-current],.segment [aria-pressed=true]')) {
      const group = button.parentElement
      const last = previous.current.get(group)
      if (last?.button === button) continue
      last?.animation?.cancel()
      let animation
      if (enabled && !reduced.matches && last?.button.isConnected) {
        const from = last.button,
          to = button
        const dx = from.offsetLeft - to.offsetLeft,
          dy = from.offsetTop - to.offsetTop
        const scale = from.offsetWidth / to.offsetWidth - 1
        const frames = travel.map((t) => ({
          transform: `translate(${dx * t}px,${dy * t}px) scaleX(${1 + scale * t})`,
        }))
        animation = to.animate(frames, { duration: 400, pseudoElement: '::before' })
      }
      previous.current.set(group, { button, animation })
    }
  })
  return root
}
