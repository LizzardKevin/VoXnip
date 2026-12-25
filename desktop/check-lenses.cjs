// Settings-only regression checks. The compositor and native window are tested separately.
const assert = require('node:assert/strict')
const path = require('node:path')
const { pathToFileURL } = require('node:url')
const { createRequire } = require('node:module')
const { chromium } = createRequire(path.resolve(__dirname, '../prototype/package.json'))('playwright-core')

async function check(browser, scale) {
  const page = await browser.newPage({
    offline: true,
    viewport: { width: 1060, height: 736 },
    deviceScaleFactor: scale,
    reducedMotion: 'reduce',
  })
  page.setDefaultTimeout(4000)
  const errors = []
  page.on('pageerror', (error) => errors.push(error.message))
  await page.addInitScript((editor) => {
    const settings = {
      brand: 'WeChat', language: 'zh', material: 'glass', theme: 'dark', size: 'compact',
      shortcut: 'Alt + A', additional: [], mouse: [false, false, false], autoUpdate: false,
      editor: { ...editor, tourDone: true }, showMeasure: true, edge: 2, shade: 56, dbl: true, fullDouble: true,
    }
    window.writes = []
    window.actions = []
    window.webgl = 0
    const getContext = HTMLCanvasElement.prototype.getContext
    HTMLCanvasElement.prototype.getContext = function (type, ...args) {
      if (type.startsWith('webgl')) window.webgl++
      return getContext.call(this, type, ...args)
    }
    window.__TAURI__ = {
      core: {
        async invoke(command, args) {
          switch (command) {
            case 'preferences':
              return { settings, plugins: [], startup: 'off', systemLanguage: 'zh', version: 'test' }
            case 'settings_window': return window.actions.push(args.op)
            case 'startup_state': return 'off'
            case 'set_glass': return args.enabled
            case 'recent_colors': return []
            case 'save_settings':
              window.writes.push(args.settings)
              if (window.rejectSave) throw Error('保存失败')
              return
            default: throw Error(command)
          }
        },
      },
    }
  }, require('./editor.json'))
  await page.goto(pathToFileURL(path.join(__dirname, 'dist/web/index.html')).href)
  await page.locator('.native-glass').waitFor()
  const nav = page.locator('nav')
  await page.locator('.segment [aria-pressed=true]').first().click()
  await page.locator('.themes [aria-pressed=true]').click()
  await nav.getByRole('button').nth(2).click()
  assert.equal(await page.evaluate(() => window.actions.includes('stop-record')), false)
  assert.equal(await page.evaluate(() => window.writes.length), 0, '重复选择当前主题和明暗模式不应保存')
  assert.equal(await nav.evaluate((el) => el.scrollWidth), await nav.evaluate((el) => el.clientWidth),
    '悬停高光不能使侧栏出现横向滚动')
  const range = page.locator('.kit-range').first()
  const field = range.getByRole('slider')
  await range.scrollIntoViewIfNeeded()
  const rect = await range.boundingBox()
  const move = (fraction, steps = 1) => page.mouse.move(
    rect.x + rect.width * fraction, rect.y + rect.height / 2, { steps }
  )
  const saves = () => page.evaluate(() => window.writes.length)
  const preview = () => page.locator('.demo-selection').evaluate((el) =>
    Number(getComputedStyle(el, '::before').opacity))
  const lens = (control) => control.locator('.lens-thumb').evaluate((el) =>
    getComputedStyle(el, '::before').backdropFilter)

  await move(0.1)
  await page.mouse.down()
  await move(0.8, 12)
  assert.equal(await field.inputValue(), '71')
  assert.equal(await range.locator('..').locator('output').textContent(), '71%')
  assert.equal(await preview(), 0.71)
  assert.equal(await saves(), 0, '拖动只更新预览，松开再保存')
  assert.match(await lens(range), /#range-lens/)
  assert.equal(await range.evaluate((el) => el.getAnimations({ subtree: true }).length), 0)
  await page.mouse.up()
  assert.equal(await saves(), 1)
  assert.equal(await page.evaluate(() => window.writes[0].shade), 71)
  assert.equal(await lens(range), 'none', '松手后应释放折射层')
  await field.press('ArrowLeft')
  assert.equal(await preview(), 0.7)
  assert.equal(await saves(), 2)
  await field.press('Home')
  assert.equal(await field.inputValue(), '15')
  await field.press('End')
  assert.equal(await field.inputValue(), '85')

  // A cancelled drag must not overwrite a previously confirmed preference.
  await field.evaluate((el) => {
    el.addEventListener('gotpointercapture', (e) => el.releasePointerCapture(e.pointerId), { once: true })
  })
  await move(0.2)
  await page.mouse.down()
  await move(0.3, 4)
  await page.mouse.up()
  assert.equal(await preview(), 0.85)
  assert.equal(await field.inputValue(), '85')
  assert.equal(await saves(), 4)
  assert.equal(await lens(range), 'none')
  await page.evaluate(() => { window.rejectSave = true })
  await move(0.1)
  await page.mouse.down()
  await page.mouse.up()
  await page.locator('.save-status.error').waitFor()
  assert.equal(await field.inputValue(), '85')
  assert.equal(await preview(), 0.85)
  await page.evaluate(() => { window.rejectSave = false })

  const toggle = page.getByRole('switch', { name: '显示选区尺寸' })
  await toggle.click()
  assert.equal(await toggle.getAttribute('aria-checked'), 'false')
  await toggle.press('Space')
  assert.equal(await toggle.getAttribute('aria-checked'), 'true')
  const box = await toggle.boundingBox()
  await page.mouse.move(box.x + box.width - 10, box.y + box.height / 2)
  await page.mouse.down()
  await page.mouse.move(box.x + 4, box.y + box.height / 2, { steps: 7 })
  assert.match(await lens(toggle), /#switch-lens/)
  await page.mouse.up()
  assert.equal(await toggle.getAttribute('aria-checked'), 'false')
  assert.equal(await saves(), 8, '单击、按空格和拖动各只切换一次')
  assert.equal(await lens(toggle), 'none')
  const interrupt = async () => {
    await page.emulateMedia({ forcedColors: 'active' })
    await page.locator('.solid').waitFor()
    await page.mouse.up()
    await page.emulateMedia({ forcedColors: 'none' })
    await page.locator('.native-glass').waitFor()
  }
  await move(0.1)
  await page.mouse.down()
  await interrupt()
  assert.equal(await preview(), 0.85, '切换系统对比度时应撤销未确认的预览')
  assert.equal(await field.inputValue(), '85')
  assert.equal(await lens(range), 'none')
  await page.mouse.move(box.x + 5, box.y + box.height / 2)
  await page.mouse.down()
  await interrupt()
  assert.equal(await toggle.getAttribute('aria-checked'), 'false')
  assert.equal(await lens(toggle), 'none')
  assert.equal(await saves(), 8)

  await nav.getByRole('button').nth(3).click()
  await page.locator('.freecolor').click()
  const dial = page.locator('.hue-dial')
  await dial.waitFor()
  const dialBox = await dial.boundingBox()
  await page.evaluate(() => {
    const paint = CanvasRenderingContext2D.prototype.putImageData
    window.rebuilds = 0
    CanvasRenderingContext2D.prototype.putImageData = function (...args) {
      window.rebuilds++
      return paint.apply(this, args)
    }
  })
  await page.mouse.move(dialBox.x + 64, dialBox.y + 10)
  await page.mouse.down()
  await page.mouse.move(dialBox.x + 118, dialBox.y + 64, { steps: 12 })
  await page.mouse.up()
  assert.equal(await dial.getAttribute('aria-valuenow'), '90')
  assert.equal(await page.evaluate(() => window.rebuilds), 0, '拖动色相不应反复生成水滴')
  const tip = await page.locator('.hue-handle').boundingBox()
  assert.ok(Math.abs(tip.x + tip.width / 2 - dialBox.x - 118) < 1)
  assert.ok(Math.abs(tip.y + tip.height / 2 - dialBox.y - 64) < 1)
  await page.keyboard.press('Escape')
  await dial.waitFor({ state: 'detached' })
  assert.equal(await saves(), 8, '取消选色不应写入偏好')
  assert.equal(await page.evaluate(() => window.webgl), 0, '设置控件不应启动独立的 WebGL 渲染器')
  assert.deepEqual(errors, [])
  await page.close()
}

async function checkLenses(browser) {
  for (const scale of [1, 1.25, 1.5, 2]) await check(browser, scale)
  console.log('通过四档缩放下的玻璃控件、实时预览、单次保存、中断与失败恢复')
}

async function test() {
  const browser = await chromium.launch()
  try {
    await checkLenses(browser)
  } finally {
    await browser.close()
  }
}

module.exports = checkLenses
if (require.main === module) {
  test().catch((error) => {
    console.error(error)
    process.exitCode = 1
  })
}
