import React, { useState } from 'react'
import { I, useHub } from '../../prototype/settings'
import { Pens } from './color-picker'
import { Reorder, ToolGlyph } from '../../prototype/customize'
import { Field, Row, Section, Select } from './controls'
import { useMatches } from './search'
import { QuickTools } from './quick-tools'

const tools = {
  move: ['MousePointer2', '选择'],
  rect: ['Square', '矩形'],
  ellipse: ['Circle', '椭圆'],
  arrow: ['ArrowUpRight', '箭头'],
  pen: ['Pencil', '画笔'],
  high: ['Highlighter', '荧光笔'],
  text: ['Type', '文字'],
  count: ['Circle1', '序号'],
  blur: ['Mask', '马赛克'],
  erase: ['Eraser', '橡皮擦'],
}

const variants = {
  arrow: { plain: ['ArrowUpRight', '直线箭头'], polyline: ['Polyline', '折线箭头'] },
  pen: { plain: ['Pencil', '普通画笔'], text: ['CircleText', '圈注 · 文字'], voice: ['CircleVoice', '圈注 · 语音'] },
  count: { plain: ['Circle1', '普通序号'], text: ['CountText', '序号 · 文字'], voice: ['CountVoice', '序号 · 语音'] },
}
const tool = (id, mode) => variants[id]?.[mode] ?? tools[id]
export const toolApi = (icon) => ({
  toolName: (id, mode) => tool(id, mode)[1],
  toolIcon: (id, mode) => icon(tool(id, mode)[0], 19),
})

function DefaultTool({ id }) {
  const { t, values, set } = useHub()
  const modes = variants[id]
  if (!modes) return null
  return (
    <Select
      label={`${t(tools[id][1])} · ${t('默认子工具')}`}
      value={values.toolVariants[id]}
      items={Object.fromEntries(Object.entries(modes).map(([key, [, name]]) => [key, t(name)]))}
      change={(mode) => set('toolVariants', { ...values.toolVariants, [id]: mode })}
    />
  )
}

export function ToolKeys() {
  const { t, values, set, api, say } = useHub()
  const [listening, listen] = useState(null)
  const visible = useMatches(t('标注快捷键'), ...values.order.map((id) => t(api.toolName(id))))
  if (!visible) return null
  function detect(e, id) {
    if (listening !== id || e.key === 'Tab') return
    e.stopPropagation()
    e.preventDefault()
    if (e.key === 'Escape') {
      listen(null)
      return
    }
    if (!/^Key[A-Z]$/.test(e.code) || e.altKey || e.ctrlKey || e.shiftKey || e.metaKey) {
      say(t('请输入单个英文字母'))
      return
    }
    const next = e.code.slice(-1)
    if (Object.entries(values.toolkeys).some(([key, value]) => key !== id && value === next)) {
      say(t('快捷键不可用'))
      return
    }
    set('toolkeys', { ...values.toolkeys, [id]: next })
    listen(null)
  }
  return (
    <Section title={t('标注快捷键')}>
      <div className="editor-keys">
        {values.order.map((id) => {
          const name = t(api.toolName(id, values.toolVariants[id]))
          return (
            <button
              key={id}
              title={name}
              aria-label={t('修改') + name}
              onClick={(e) => {
                e.currentTarget.focus()
                listen(id)
              }}
              onBlur={() => listen(null)}
              onKeyDown={(e) => detect(e, id)}
            >
              <ToolGlyph id={id} />
              <kbd>{listening === id ? '…' : values.toolkeys[id]}</kbd>
            </button>
          )
        })}
      </div>
    </Section>
  )
}

function FontPicker() {
  const { t, values, set, invoke, say } = useHub()
  const fonts = new Set([
    'Microsoft YaHei UI',
    'DengXian',
    'KaiTi',
    'Segoe UI',
    'Arial',
    'Consolas',
    values.face,
  ])
  const names = { 'Microsoft YaHei UI': '微软雅黑', DengXian: '等线', KaiTi: '楷体' }
  const items = Object.fromEntries(
    [...fonts].map((font) => [font, (document.documentElement.lang === 'zh' && names[font]) || font])
  )
  async function choose() {
    try {
      const picked = await invoke('choose_font', { current: values.face })
      if (picked) set('face', picked)
    } catch {
      say(t('无法选择字体'))
    }
  }
  return (
    <Row label={t('字体')} mark="Type" keywords={[...fonts, ...Object.values(items), t('选择系统字体')]}>
      <Select label={t('字体')} items={items} change={(v) => set('face', v)} value={values.face} />
      <button
        className="font-picker"
        title={t('选择系统字体')}
        aria-label={t('选择系统字体')}
        onClick={choose}
      >
        <I name="Plus" size={16} />
      </button>
    </Row>
  )
}

export function Annotation() {
  const { t, values, set } = useHub()
  return (
    <>
      <Section title={t('工具栏')}>
        <Row
          label={t('工具顺序与可见性')}
          mark="GripVertical"
          stacked
          hint={t('拖动图标排序，点眼睛切换显示，点下拉箭头选择默认子工具')}
          keywords={Object.values(variants).flatMap((group) => Object.values(group).map(([, name]) => t(name)))}
        >
          <Reorder value={values.order} change={(v) => set('order', v)} renderChoice={(id) => <DefaultTool id={id} />} />
        </Row>
        <QuickTools tools={tools} variants={variants} />
        <Field name="tips" title="显示工具名称与快捷键" icon="Info" />
        <Field name="motion" title="界面动效" icon="Waves" />
      </Section>
      <Section title={t('图形与画笔')}>
        <Row label={t('默认标注颜色')} mark="Palette" hint={t('双击色块可修改颜色')}>
          <Pens />
        </Row>
        <Field
          name="cycleNoteColors"
          title="圈注与序号自动换色"
          icon="Palette"
          hint="每组从色板换一种颜色，标记和文字始终同色"
        />
        <Field name="thick" title="线条粗细" icon="arrow" range={[1, 16, ' px']} />
        <Field
          name="smooth"
          title="笔迹平滑"
          icon="Waves"
          items={{ off: '关', light: '较弱', strong: '较强' }}
        />
        <Field
          name="arrow"
          title="箭头样式"
          icon="ArrowUpRight"
          items={{ solid: '实心', open: '线形', double: '双向', dash: '虚线' }}
        />
        <Field name="dash" title="虚线" icon="Minus" />
        <Field name="round" title="圆角矩形" icon="SquareRoundCorner" />
        <Field name="fill" title="图形填充" icon="PaintBucket" />
        <Field name="opacity" title="荧光笔不透明度" icon="Highlighter" range={[10, 100, '%']} />
      </Section>
      <Section title={t('文字与序号')}>
        <FontPicker />
        <Field name="font" title="默认字号" icon="CaseSensitive" range={[12, 96, ' px']} />
        <Field name="bold" title="粗体" icon="Bold" />
        <Field name="stroke" title="文字描边" icon="Type" />
        <Field name="background" title="文字背景" icon="Square" />
        <Field name="letters" title="字母序号" icon="Hash" />
      </Section>
      <Section title={t('隐私遮挡')}>
        <Field
          name="mask"
          title="默认遮挡方式"
          icon="Mask"
          items={{ pixel: '马赛克', blur: '模糊', cover: '纯色遮盖' }}
        />
        <Field name="maskSize" title="遮挡强度" icon="Mask" range={[6, 48, ' px']} />
      </Section>
    </>
  )
}
