import React, { useRef } from 'react'
import { useHub } from '../../prototype/settings'
import { Slider } from './lenses'
import { Row, Section, Field, WindowToggle } from './controls'
export function Capture() {
  const { config, t, update, accent } = useHub()
  const preview = useRef(null)
  const slider = (id, label, ic, min, max, unit) => (
    <Row label={t(label)} mark={ic}>
      <Slider
        r={{ label: t(label), opts: [min, max, unit] }}
        value={config[id]}
        preview={(v) => {
          const frame = preview.current
          if (v == null) frame.style.removeProperty('--preview-' + id)
          else frame.style.setProperty('--preview-' + id, id === 'shade' ? v / 100 : v + 'px')
        }}
        change={(v) => update({ [id]: v })}
      />
    </Row>
  )

  return (
    <>
      <div
        className="demo-selection"
        aria-hidden="true"
        ref={preview}
        style={{ '--edge-width': config.edge + 'px', '--shade-opacity': config.shade / 100 }}
      >
        <div style={{ borderColor: accent }}>
          {(config.showMeasure || config.editor.coordinate) && (
            <span>
              {[config.showMeasure && '640 × 360', config.editor.coordinate && '(120, 80)']
                .filter(Boolean)
                .join(' · ')}
            </span>
          )}
        </div>
      </div>
      <Section title={t('选区与辅助信息')}>
        <Field name="hints" title="显示操作提示" icon="Info" hint="截图和标注时提示当前可用的操作" />
        <Field
          name="snap"
          title="智能吸附"
          icon="Crosshair"
          items={{ controls: '窗口和控件', window: '仅窗口', off: '关' }}
        />
        {config.editor.snap !== 'off' && <Field name="autoSnap" title="常驻智能吸附" hint="单击选择窗口或控件，拖动自由框选，按住 Alt 暂停吸附" icon="ScanLine" />}
        <WindowToggle name="showMeasure" title="显示选区尺寸" mark="crop" />
        <Field name="magnifier" title="显示放大镜" icon="ZoomIn" />
        <Field name="coordinate" title="显示坐标" icon="Crosshair" />
        {slider('shade', '选区外暗度', 'Moon', 15, 85, '%')}
        {slider('edge', '边框粗细', 'Square', 1, 5, ' px')}
      </Section>
      <Section title={t('完成与取消')}>
        <WindowToggle name="dbl" title="双击选区复制" mark="MousePointerClick" />
        <WindowToggle
          name="fullDouble"
          title="双击左键截取全屏"
          mark="Expand"
          hint="自由框选时，未选区域直接双击即可复制全屏"
        />
      </Section>
      <Section title={t('桌面贴图')}>
        <Field name="pinTop" title="默认置顶" icon="Pin" />
        <Field name="pinZoom" title="滚轮缩放" icon="ZoomIn" />
        <Field name="pinClose" title="双击关闭贴图" icon="X" />
        <Field name="pinAlpha" title="贴图不透明度" icon="Layers" range={[30, 100, '%']} />
      </Section>
    </>
  )
}
