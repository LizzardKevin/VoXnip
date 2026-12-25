// Settings business logic in Chromium. The Windows checks separately verify
// the compositor, global shortcuts, clipboard contents and actual window bounds.
const assert = require('node:assert/strict')
const path = require('node:path')
const { pathToFileURL } = require('node:url')
const { createRequire } = require('node:module')
const { chromium } = createRequire(path.resolve(__dirname, '../prototype/package.json'))('playwright-core')
const themeNames = ['ChatGPT', 'Claude', 'Gemini', 'WorkBuddy', 'GitHub', 'WeChat']

async function checkToolOrder(page) {
  const strip = page.locator('.orderstrip')
  const order = () => page.evaluate(() => window.saved.editor.order)
  const clean = async () => {
    assert.equal(await page.locator('.held-icon,.insert-at').count(), 0, '松手或取消后不应残留拖动图标和插槽')
  }
  const drag = async (from, to, cancel) => {
    await strip.scrollIntoViewIfNeeded()
    await strip.evaluate(async (node) => {
      const animations = Array.from(node.children).flatMap((slot) => slot.getAnimations())
      await Promise.allSettled(animations.map((animation) => animation.finished))
    })
    const before = await order()
    const handles = strip.locator('.handle')
    const start = await handles.nth(from).boundingBox()
    const end = await handles.nth(to).boundingBox()
    await page.mouse.move(start.x + start.width / 2, start.y + start.height / 2)
    await page.mouse.down()
    if (from === 0) await page.waitForTimeout(550) // Reproduce holding before dragging.
    await page.mouse.move(end.x + end.width / 2, end.y + end.height / 2, { steps: 12 })
    await page.locator('.held-icon').waitFor()
    await page.mouse.move(end.x + end.width / 2, end.y + end.height + 10)
    assert.deepEqual(await order(), before, '拖动预览不能提前改写设置')
    if (cancel) await cancel()
    await page.mouse.up()
    await page.mouse.move(start.x, start.y)
    await clean()
    assert.equal(await strip.evaluate(node => Array.from(node.children).every(slot =>
      getComputedStyle(slot).transform === 'none')), true, '放置或取消后应立即允许再次拖动')
    const expected = [...before]
    if (!cancel) expected.splice(to, 0, ...expected.splice(from, 1))
    assert.deepEqual(await order(), expected, '只在松手时保存最终插槽的顺序')
    assert.deepEqual(await strip.locator('.slot').evaluateAll((nodes) => nodes.map(n => n.dataset.item)), expected)
  }
  await drag(8, 1)
  await drag(1, 8)
  await drag(0, 9)
  await drag(9, 0)
  await drag(2, 6, () => page.keyboard.press('Escape'))
  await drag(3, 5, () => page.evaluate(() => window.dispatchEvent(new Event('blur'))))
  await strip.evaluate((node) => {
    node.addEventListener('gotpointercapture', (e) => { node.dataset.pointer = e.pointerId }, { once: true })
  })
  await drag(1, 4, () => strip.evaluate((node) => node.releasePointerCapture(Number(node.dataset.pointer))))
  const viewport = page.viewportSize()
  await page.setViewportSize({ width: 660, height: 480 })
  await drag(4, 8)
  await drag(8, 4)
  await page.setViewportSize(viewport)
}

async function test() {
  const browser = await chromium.launch()
  try {
    const page = await browser.newPage({ offline: true, viewport: { width: 1060, height: 736 } })
    const errors = []
    page.on('pageerror', (error) => errors.push(error.message))
    page.on('console', (msg) => {
      if (msg.type() === 'error') errors.push(msg.text())
    })
    page.setDefaultTimeout(4000)
    await page.addInitScript(({editor,bundled}) => {
      if (location.search.includes('elevated')) editor.tourDone = true
      const settings = {
        autoUpdate: false,
        brand: 'WeChat',
        theme: 'dark',
        language: 'auto',
        size: 'compact',
        material: 'solid',
        print: true,
        winS: true,
        shortcut: 'Alt + A',
        additional: [],
        mouse: [false, false, false],
        fullDouble: true,
        dbl: true,
        showMeasure: true,
        edge: 2,
        shade: 56,
        editor,
      }
      window.calls = []
      window.saved = settings
      window.plugins = []
      window.pluginCalls = []
      window.voiceInstalled = false
      window.componentChecks = 0
      window.micCalls = []
      Object.defineProperty(navigator, 'clipboard', {
        value: {
          writeText: async (text) => {
            window.promptText = text
          },
        },
      })
      window.__TAURI__ = {
        core: {
          Channel: class {},
          async invoke(command, args) {
            switch (command) {
              case 'recent_colors': return window.recentColors || []
              case 'remember_color': window.recentColors=[args.color]; return
              case 'check_updates':
                window.updateCalls = (window.updateCalls || 0) + 1
                if (window.updateError) throw window.updateError
                return {state:window.updateState || 'unpublished',version:'0.1.1'}
              case 'preferences':
                return {
                  settings,
                  plugins: window.plugins,
                  defaultShortcut: settings.shortcut,
                  systemLanguage: 'en',
                  startup: 'off',
                  version: '0.1.2',
                  defaultFolder: 'D:\\Pictures\\VoXnip',
                  elevated: new URL(location.href).searchParams.has('elevated'),
                }
              case 'choose_folder':
                return window.testFolder ?? null
              case 'choose_font':
                return 'Consolas'
              case 'components':
                window.componentChecks++
                return {
                  voice: window.voiceInstalled,
                  busy: false,
                }
              case 'model_action': {
                window.modelCalls = [...(window.modelCalls || []), args.op]
                if (args.op === 'acceptRuntime') window.modelError = window.afterConsent
                if (args.op === 'download') {
                  args.events.onmessage({bytes:1800000000,total:3413361504,speed:18000000,free:6000000000})
                  window.modelError = ''
                }
                if (window.modelError) throw window.modelError
                return
              }
              case 'bundled_plugins': return bundled
              case 'fetch_official':
                args.events.onmessage(50)
                if (window.fetchError) throw window.fetchError
                return {info:window.file, digest:window.file.id + '@' + window.file.version}
              case 'inspect_plugin': {
                window.pluginCalls.push([command, args.key])
                if (window.pluginError) throw window.pluginError
                if (!window.file) return null
                if (window.file.signed && !window.file.official) {
                  if (args.key === null) throw 'unknownPublisher'
                  if (args.key !== 'example') throw 'invalidKey'
                }
                return { info: window.file, digest: window.file.id + '@' + window.file.version }
              }
              case 'confirm_plugin': {
                window.pluginCalls.push([command, args.digest])
                const file = window.file
                if (args.digest !== file.id + '@' + file.version) throw 'changed'
                const old = window.plugins.find((p) => p.id === file.id)
                const active = old?.active ?? !window.plugins.some((p) => p.capability === file.capability)
                window.plugins = window.plugins.filter((p) => p.id !== file.id)
                window.plugins.push({ ...file, active, enabled: old?.enabled ?? true, canRollback: !!old })
                return window.plugins
              }
              case 'configure_plugin': {
                const p = window.plugins.find((x) => x.id === args.id)
                if (!p) throw 'unavailable'
                window.plugins = window.plugins.map((plugin) =>
                  plugin === p ? { ...plugin, settingsValues: args.values } : plugin
                )
                return window.plugins
              }
              case 'manage_plugin': {
                const { id, op } = args
                window.pluginCalls.push([command, id, op])
                const current = window.plugins.find((p) => p.id === id)
                if (!current) throw 'unavailable'
                const same = (p) => p.capability === current.capability
                const other = window.plugins.some((p) => same(p) && p.id !== id && p.active)
                window.plugins = window.plugins
                  .filter((p) => op !== 'uninstall' || p.id !== id)
                  .map((p) => {
                    if (op === 'select' && same(p)) return { ...p, active: p.id === id }
                    if (p.id !== id) return p
                    if (op === 'rollback') return { ...p, version: '0.1.0', canRollback: false }
                    if (op === 'disable') return { ...p, enabled: false, active: false }
                    if (op === 'enable') return { ...p, enabled: true, active: !other }
                    throw Error(op)
                  })
                return window.plugins
              }
              case 'change_voice':
                window.voiceInstalled = args.op !== 'uninstall'
                return
              case 'voice_devices':
                window.micCalls.push('devices')
                return [{ id: 'mic', name: 'USB Microphone ' + 'X'.repeat(120) }]
              case 'voice_test':
                window.micCalls.push(args.device)
                if (window.noSound) throw 'silent'
                window.sample = args.events
                window.sample.onmessage({ phase: 'recording', level: 0.75 })
                return new Promise((resolve) => {
                  window.finishTest = resolve
                })
              case 'voice_test_stop':
                window.micCalls.push('stop')
                window.sample.onmessage({ phase: 'playing', level: 0.5 })
                return
              case 'voice_test_cancel':
                window.micCalls.push('cancel')
                window.finishTest()
                return
              case 'set_glass':
                return args.enabled
              case 'startup_state':
                return 'off'
              case 'set_startup':
                return args.enable ? 'on' : 'off'
              case 'record_shortcut':
                window.recording = args.channel
                return
              case 'save_settings':
                if (window.rejectChange) {
                  window.rejectChange = false
                  throw Error('保存失败')
                }
                window.saved = args.settings
                return
              case 'settings_window':
                window.calls.push(args.op)
                return
              default:
                throw Error(command)
            }
          },
        },
      }
    }, {editor:require('./editor.json'),bundled:Object.keys(require('./official-plugins.json'))})
    await page.goto(pathToFileURL(path.join(__dirname, 'dist', 'web', 'index.html')).href)
    const click = (selector) => page.locator(selector).first().click()
    const nav = (i) => page.locator('nav button').nth(i).click()
    const lang = (code) => page.locator('select').selectOption(code)
    const saved = () => page.evaluate(() => window.saved)
    await page.locator('nav').waitFor()
    const tour = page.getByRole('dialog')
    await tour.waitFor()
    assert.match(await tour.innerText(), /Alt \+ A/)
    assert.equal((await saved()).editor.tourDone, false)
    await tour.getByRole('button', { name: 'Skip' }).click()
    assert.equal((await saved()).editor.tourDone, true)
    assert.equal((await saved()).editor.font, 24)
    await click('[data-replay]')
    await page.keyboard.press('Escape')
    await tour.waitFor({ state: 'detached' })
    assert.equal(await page.evaluate(() => window.calls.includes('close')), false)
    assert.equal(await page.locator('.version').textContent(), 'VoXnip · 0.1.2')
    assert.equal((await saved()).autoUpdate, false)
    assert.equal(await page.evaluate(()=> window.updateCalls || 0),0)
    const autoUpdate = page.getByRole('switch',{name:'Automatic updates'})
    await autoUpdate.click()
    assert.equal((await saved()).autoUpdate, true)
    await autoUpdate.click()
    await click('[data-check-update]')
    await page.locator('[data-update-state="unpublished"]').waitFor()
    await page.evaluate(()=>{ window.updateError='rate_limited' })
    await click('[data-check-update]')
    await page.locator('[data-update-state="rate_limited"]').waitFor()
    for (const code of ['invalid','manifest_invalid','unwritable','location','incomplete','stage_busy','launch_failed']) {
      await page.evaluate(value=>{window.updateError=value},code)
      await click('[data-check-update]')
      await page.locator(`[data-update-state="${code}"]`).waitFor()
    }
    await page.evaluate(()=>{window.updateError=null;window.updateState='pending'})
    await click('[data-check-update]')
    await page.locator('[data-update-state="pending"]').waitFor()
    assert.equal(await page.locator('[data-check-update]').count(), 0)
    assert.match(await page.locator('[data-update-state="pending"]').innerText(), /Quit and reopen/)
    assert(!await page.evaluate(() => window.calls.includes('quit')))
    await click('[data-apply-update]')
    await page.waitForFunction(() => window.calls.includes('quit'))
    await page.locator('.hub-scroll').evaluate(e=>e.scrollTop=0)
    console.log('通过自动更新默认关闭、设置持久化、手动检查、验签异常和下次启动状态')
    assert.equal(await page.locator('.run-level').textContent(), 'Standard user')
    assert.equal(await page.locator('nav button').count(), 6)
    const search = page.locator('.hub-search input')
    await page.keyboard.press('Control+f')
    assert.equal(
      await search.evaluate((node) => node === document.activeElement),
      true,
      'Ctrl+F 应聚焦设置搜索'
    )
    await search.fill('Qwen')
    await page.locator('[data-action="get-agent"]').waitFor()
    assert.equal(await page.getByRole('switch', { name: /Qwen/ }).count(), 0)
    assert.equal(await page.locator('.hub-row:visible').count(), 1)
    await search.fill('Win+Shift+S')
    assert.equal(await page.locator('.hub-row:visible').count(), 1)
    await search.fill('unmatched-keyword')
    assert.equal(await page.locator('.no-hits').isVisible(), true)
    await search.press('Escape')
    assert.equal(await search.inputValue(), '')
    assert.equal(await page.evaluate(() => window.calls.includes('close')), false)
    for (const query of [...themeNames, '微信']) {
      await search.fill(query.toLowerCase())
      assert.equal(await page.locator('.themes:visible').count(), 1, query)
    }
    assert.equal(await page.evaluate(() => window.componentChecks), 0, '搜索无关设置时不应查询组件状态')
    assert.deepEqual(await page.evaluate(() => window.micCalls), [], '搜索无关设置时不读取设备')
    await nav(0)
    assert.equal(await search.inputValue(), '')
    assert.match(await page.title(), /^VoXnip/)
    const logo = page.locator('.hub-name svg')
    assert.equal(await logo.getAttribute('aria-label'), 'VoXnip')
    assert.equal(await logo.locator('title').textContent(), 'VoXnip')
    assert.equal(
      await logo.evaluate(
        (el) =>
          el.getBBox().x + el.getBBox().width <= el.viewBox.baseVal.width && el.viewBox.baseVal.width === 486
      ),
      true,
      '设置左上角只显示图标和 VoXnip'
    )
    assert.equal(await page.locator('html').getAttribute('lang'), 'en')
    assert.equal(
      await page.locator('.window-shell').evaluate((el) => getComputedStyle(el).borderRadius),
      '27px'
    )
    assert.equal(await page.locator('select option').count(), 7)
    const themeLabels = page.locator('.themes button span')
    assert.deepEqual(await themeLabels.allTextContents(), themeNames)
    assert.equal(await page.locator('.themes [aria-pressed=true] span').textContent(), 'WeChat')
    assert.deepEqual(
      await page.locator('.themes button').evaluateAll((list) =>
        list.map((b) => b.style.getPropertyValue('--brand'))
      ),
      ['#82d3ff', '#f9a080', '#bfaaff', '#45dabb', '#d3dce7', '#c4f678']
    )
    const themeRows = await page
      .locator('.themes button')
      .evaluateAll((list) => new Set(list.map((el) => el.offsetTop)).size)
    assert.equal(themeRows, 1, '默认窗口的六个主题应在一排')
    const choose = async (name) => page.getByRole('button', { name, exact: true }).click()
    const glass = page.locator('.native-glass')
    await choose('Liquid Glass')
    await glass.waitFor()
    const language = page.locator('.language-select select')
    const openLanguage = async (isGlass) => {
      await language.click()
      const menu = await language.evaluate(async (el) => {
        await new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)))
        const style = getComputedStyle(el, '::picker(select)')
        const first = el.options[0].getBoundingClientRect()
        const last = el.options[el.length - 1].getBoundingClientRect()
        if (first.top < el.getBoundingClientRect().bottom || last.bottom > innerHeight)
          return { first: first.top, last: last.bottom, field: el.getBoundingClientRect().bottom, height: innerHeight }
        return [el.matches(':open'), style.appearance, style.backdropFilter !== 'none']
      })
      assert.deepEqual(menu, [true, 'base-select', isGlass], '语言菜单应向下完整展开，跟随当前界面材质')
    }
    await openLanguage(true)
    await page.keyboard.press('ArrowDown')
    await page.keyboard.press('Escape')
    assert.equal(await language.evaluate((el) => el.matches(':open')), false)
    assert.equal(await page.evaluate(() => window.calls.includes('close')), false, 'Esc 只应收起语言菜单')
    assert.equal((await saved()).language, 'auto')
    await language.press('Space')
    await page.keyboard.press('ArrowDown')
    await page.keyboard.press('Enter')
    assert.equal((await saved()).language, 'zh')
    await openLanguage(true)
    await language.locator('option[value=auto]').click()
    assert.equal((await saved()).language, 'auto')
    const active = glass.locator('.segment').first().locator('[aria-pressed=true]')
    await choose('Light')
    assert.equal(await active.innerText(), 'Light')
    assert.equal(
      await active.evaluate((el) => getComputedStyle(el, '::before').content),
      '""',
      '选中的分段需要独立的玻璃底片'
    )
    await page.emulateMedia({ reducedMotion: 'reduce' })
    await choose('Dark')
    assert.equal(
      await active.evaluate((el) => el.getAnimations().some((a) => a.effect.pseudoElement)),
      false,
      '减少动态效果时选中底片应直接到位'
    )
    await page.emulateMedia({ reducedMotion: 'no-preference' })
    await nav(2)
    await glass.locator('[role=slider]').first().waitFor()
    const slider = glass.locator('[role=slider]').first()
    await slider.press('ArrowRight')
    assert.equal((await saved()).shade, 57)
    await slider.press('ArrowLeft')
    await nav(0)
    await choose('Solid')
    await glass.waitFor({ state: 'detached' })
    await openLanguage(false)
    await page.keyboard.press('Escape')
    assert.equal(await page.locator('#hub canvas').count(), 0, '切回纯色时清掉玻璃控件')
    assert.equal((await saved()).shade, 56)
    for (const id of themeNames) {
      await page.getByRole('button', { name: id, exact: true }).click()
      assert.equal((await saved()).brand, id)
    }
    await page.getByRole('button', { name: 'Light', exact: true }).click()
    const previewPlugin = (kind, overrides = {}) => {
      // The 0.1.0 OCR provider remains installable alongside the combined reader.
      if (kind === 'ocr') {
        const bundle = previewPlugin('recognition')
        return { ...bundle, id: 'org.voxnip.ocr', name: { zh: '图片文字识别', en: 'Text recognition' },
          capability: 'ocr', version: '0.1.0', protocol: 'selection-png/2', access: ['selection.image'],
          settings: bundle.settings.slice(0, 1), settingsValues: { language: 'auto' }, ...overrides }
      }
      const { id, name, capability, version, publisher, access, format, protocol, settings } = require(
        '../plugins/' + kind + '/plugin.json'
      )
      return {
        id,
        name,
        capability,
        version,
        access,
        format,
        protocol,
        settings,
        settingsValues: Object.fromEntries(settings.map((f) => [f.key, f.default])),
        publisher: publisher.name,
        fingerprint: 'ac58023f'.repeat(8),
        signed: true,
        official: true,
        development: false,
        enabled: true,
        active: false,
        canRollback: false,
        ...overrides,
      }
    }
    const reader = previewPlugin('ocr', {
      id: 'example.reader',
      format: 1,
      settings: [],
      settingsValues: {},
      version: '0.1.0',
      name: { zh: '社区文字识别示例', en: 'Community Reader Example' },
      publisher: 'Example Reader',
      official: false,
      signed: false,
    })
    const file = (info) =>
      page.evaluate((data) => {
        window.file = data
      }, info)
    const pluginDialog = page.locator('.plugin-dialog')
    const dialogAction = (action) => pluginDialog.locator('[data-action="' + action + '"]').click()
    const control = (id, action) => page.locator('[data-id="' + id + '"] [data-action="' + action + '"]')
    const showFile = async (info, kind = 'all') => {
      await file(info)
      await click('[data-plugin="' + kind + '"][data-action="import"]')
    }
    const removePlugin = async (id) => {
      await control(id, 'manage').click()
      await dialogAction('uninstall')
      await dialogAction('uninstall')
      await control(id, 'manage').waitFor({ state: 'detached' })
    }
    await nav(5)
    await showFile(previewPlugin('ocr'))
    await dialogAction('preview')
    await showFile(reader)
    await dialogAction('preview')
    await dialogAction('risk')
    await nav(0)
    for (const code of ['zh', 'en', 'ja', 'ko', 'es', 'fr']) {
      await lang(code)
      await page.waitForFunction((c) => document.documentElement.lang === c, code)
      assert.deepEqual(await themeLabels.allTextContents(), themeNames)
      assert.deepEqual(await page.locator('.themes button').allTextContents(), themeNames)
      assert.equal(await page.locator('.themes button small').count(), 0)
      assert.equal(await page.locator('.themes button:nth-child(2) svg path').count(), 11)
      const hint = await page.locator('.hub-row:has(.themes) .row-name small').textContent()
      if (code !== 'zh') assert.notEqual(hint, '配色参考')
      for (const id of themeNames) {
        const label = hint + ' · ' + id
        assert.equal(await page.getByRole('button', { name: id, exact: true }).getAttribute('title'), label)
      }
      await search.fill('SenseVoice')
      await page.locator('[data-action="components"]').waitFor()
      assert.equal(await page.locator('.hub-row:visible').count(), 1)
      assert.equal(await page.locator('[data-voice="install"]').count(), 0)
      await search.press('Escape')
      for (const [width, height, roomy] of [
        [1060, 736, false],
        [820, 570, false],
        [660, 480, false],
        [660, 480, true],
      ]) {
        await page.setViewportSize({ width, height })
        await page.locator('.segment').last().locator('button').nth(Number(roomy)).click()
        assert.equal(
          await page.locator('.themes button :is(span,small)').evaluateAll((labels) =>
            labels.length === 6 && labels.every((el) =>
              el.scrollWidth <= el.clientWidth && el.offsetWidth <= el.parentElement.clientWidth
            )
          ),
          true,
          code + ' ' + width + 'px 每个主题只显示一行完整的软件名'
        )
        if (width === 660 && roomy) {
          await openLanguage(false)
          await page.keyboard.press('Escape')
          await click('[data-replay]')
          for (let step = 0; step < 2; step++) {
            assert.equal(
              await tour.evaluate(
                (el) => el.scrollWidth <= el.clientWidth && el.scrollHeight <= el.clientHeight
              ),
              true,
              code + ' 教程溢出'
            )
            if (code !== 'zh') assert.doesNotMatch(await tour.innerText(), /截图与标注|整图说明|长按序号/)
            await tour.locator('.primary').click()
          }
          await tour.waitFor({ state: 'detached' })
        }
        for (const tab of [0, 1, 2, 3, 4, 5]) {
          await nav(tab)
          const overflow = await page.evaluate(() =>
            [...document.querySelectorAll('.hub-scroll,.settings-layout,.side-rail,.hub-content,.hub-foot,.menu-select,.menu-select select')]
              .filter((x) => x.scrollWidth > x.clientWidth + 1)
              .map((x) => x.className)
          )
          assert.deepEqual(overflow, [], `${code} ${width} 第 ${tab + 1} 页出现横向溢出`)
        }
        await nav(5)
        await control(reader.id, 'select').waitFor()
        await showFile({ ...reader, version: '0.2.0' })
        const preview = await pluginDialog.innerText()
        assert.match(preview, /0\.1\.0 → 0\.2\.0/)
        if (code !== 'zh') assert.doesNotMatch(preview, /来源未验证|声明的访问|发布者|文件指纹/)
        const clipped = await page
          .locator('.plugin-dialog,.plugin-controls,.plugin-body,.plugin-footer')
          .evaluateAll((nodes) =>
            nodes.filter((n) => n.scrollWidth > n.clientWidth + 1).map((n) => n.className)
          )
        assert.deepEqual(clipped, [], code + ' 插件列表或预览溢出')
        await dialogAction('preview')
        await dialogAction('cancel')
        assert.equal(await control(reader.id, 'settings').count(), 0, '没有声明参数的第三方插件不显示空设置')
        await control(reader.id, 'manage').click()
        await page.keyboard.press('Escape')
        await pluginDialog.waitFor({ state: 'detached' })
        await nav(0)
      }
    }
    console.log('通过六种显示语言、六套主题、紧凑与宽松布局、三档窗口宽度和大圆角')
    await page.setViewportSize({ width: 1060, height: 736 })
    await lang('zh')
    await nav(1)
    await click('.captureKey')
    await page.keyboard.press('Meta+Shift+s')
    assert.equal((await saved()).shortcut, 'Alt + A')
    await page.keyboard.press('Escape')
    await click('.captureKey')
    await page.keyboard.press('Control+Shift+k')
    assert.equal((await saved()).shortcut, 'Ctrl + Shift + K')
    await click('.extra .quiet')
    await page.evaluate(() => window.recording.onmessage('Alt + A'))
    await page.waitForFunction(() => window.saved.additional.length === 1)
    await click('.extra .quiet')
    await page.evaluate(() => window.recording.onmessage('Alt + A'))
    assert.equal((await saved()).additional.length, 1)
    await page.keyboard.press('F8')
    assert.deepEqual((await saved()).additional, ['Alt + A', 'F8'])
    assert.equal(await page.locator('.extra .quiet').count(), 0)
    await click('.row-control > button.inline-action')
    assert.equal((await saved()).shortcut, 'Alt + A')
    assert.deepEqual((await saved()).additional, ['Ctrl + Shift + K', 'F8'])
    await click('.extra .inline-action')
    assert.deepEqual((await saved()).additional, ['F8'])
    await click('.captureKey')
    await page.keyboard.press('Escape')
    assert.equal((await saved()).shortcut, 'Alt + A')
    await click('[role=switch]')
    assert.equal((await saved()).print, false)
    await page.evaluate(() => {
      window.rejectChange = true
    })
    await click('[role=switch]')
    await page.locator('.save-status.error').waitFor()
    assert.equal(await page.locator('[role=switch]').first().getAttribute('aria-checked'), 'false')
    await nav(2)
    await page.getByRole('switch', { name: '显示操作提示' }).click()
    assert.equal((await saved()).editor.hints, false)
    assert.equal((await saved()).editor.tips, true)
    await page.getByRole('switch', { name: '双击左键截取全屏' }).click()
    assert.equal((await saved()).fullDouble, false)
    const dimension = page.getByRole('switch', { name: '显示选区尺寸' })
    const coords = page.getByRole('switch', { name: '显示坐标' })
    await dimension.click()
    assert.equal(await page.locator('.demo-selection span').count(), 0)
    await coords.click()
    assert.equal(await page.locator('.demo-selection span').innerText(), '(120, 80)')
    await dimension.click()
    assert.match(await page.locator('.demo-selection span').innerText(), /640 × 360.*120, 80/)
    await coords.click()
    assert.equal(await page.locator('.demo-selection span').innerText(), '640 × 360')
    await nav(3)
    assert.equal(await page.getByText('画笔手写识别').count(), 0, '标注设置不再重复展示插件')
    await nav(5)
    await showFile(null)
    assert.equal(await pluginDialog.count(), 0)
    for (const kind of ['recognition', 'translate', 'redact', 'stitch']) {
      const plugin = previewPlugin(kind)
      await showFile(plugin)
      assert.match(await pluginDialog.innerText(), /官方插件 · 签名已验证/)
      assert.match(await pluginDialog.innerText(), /公钥指纹/)
      assert.equal(await pluginDialog.locator('.plugin-hash').textContent(), plugin.fingerprint)
      await dialogAction('preview')
      await control(plugin.id, 'settings').click()
      const field = plugin.settings[0]
      if (field.type === 'toggle') {
        await pluginDialog.getByRole('switch').first().click()
      } else {
        await pluginDialog.locator('select').first().selectOption(field.options[1].value)
      }
      const value = await page.evaluate((id) => window.plugins.find((p) => p.id === id).settingsValues, plugin.id)
      assert.equal(value[field.key], field.type === 'toggle' ? !field.default : field.options[1].value)
      await dialogAction('done')
      await removePlugin(plugin.id)
      assert.equal(await control(plugin.id, 'settings').count(), 0)
    }
    const official = previewPlugin('ocr')
    await control(official.id, 'settings').click()
    await pluginDialog.locator('select').selectOption('zh')
    await page.keyboard.press('Escape')
    await control(official.id, 'settings').click()
    assert.equal(await pluginDialog.locator('select').inputValue(), 'zh')
    await dialogAction('done')
    await control(reader.id, 'manage').click()
    await file(official)
    await dialogAction('update')
    assert.match(await pluginDialog.innerText(), /请选择对应的插件文件/)
    await dialogAction('cancel')
    await control(reader.id, 'select').click()
    await control(official.id, 'select').waitFor()
    await control(reader.id, 'disable').click()
    assert.equal(await control(reader.id, 'select').count(), 0)
    await control(reader.id, 'enable').click()
    await control(reader.id, 'manage').click()
    await file({ ...reader, version: '0.2.0' })
    await dialogAction('update')
    assert.match(await pluginDialog.innerText(), /来源未验证 · 未签名/)
    assert.match(await pluginDialog.innerText(), /遮挡后的选区图片/)
    assert.doesNotMatch(await pluginDialog.innerText(), /官方插件|签名已验证/)
    await dialogAction('preview')
    assert.equal(await page.evaluate(() => window.plugins.at(-1).version), '0.1.0')
    await dialogAction('risk')
    await control(reader.id, 'manage').click()
    assert.match(await pluginDialog.innerText(), /0\.2\.0/)
    await dialogAction('rollback')
    await dialogAction('rollback')
    await control(reader.id, 'manage').click()
    assert.match(await pluginDialog.innerText(), /0\.1\.0/)
    await dialogAction('uninstall')
    await page.keyboard.press('Escape')
    assert.equal(await page.evaluate(() => window.calls.includes('close')), false)
    await removePlugin(reader.id)
    const duplicate = { ...reader, name: official.name }
    await showFile(duplicate)
    await dialogAction('preview')
    await dialogAction('risk')
    await page.getByRole('group', { name: '图片文字识别 · example.reader' }).waitFor()
    await removePlugin(reader.id)
    await removePlugin(official.id)
    await showFile({ ...reader, signed: true })
    const publicKey = page.getByRole('textbox', { name: '发布者公钥' })
    await publicKey.fill('bad')
    await dialogAction('key')
    await pluginDialog.getByRole('alert').waitFor()
    await publicKey.fill(' example ')
    await dialogAction('key')
    assert.deepEqual(await page.evaluate(() => window.pluginCalls.slice(-3)), [
      ['inspect_plugin', null],
      ['inspect_plugin', 'bad'],
      ['inspect_plugin', 'example'],
    ])
    assert.match(await pluginDialog.innerText(), /社区插件 · 签名已验证/)
    await file({ ...reader, version: '0.2.0' })
    await dialogAction('preview')
    assert.match(await pluginDialog.innerText(), /文件已更改/)
    await dialogAction('cancel')
    assert.equal(await page.evaluate(() => window.plugins.length), 0)
    await showFile({ ...official, development: true })
    assert.match(await pluginDialog.innerText(), /测试签名/)
    assert.doesNotMatch(await pluginDialog.innerText(), /官方插件/)
    await dialogAction('cancel')
    await page.evaluate(() => {
      window.pluginError = 'invalidSignature'
    })
    await showFile(official)
    assert.match(await pluginDialog.innerText(), /签名验证失败/)
    await dialogAction('cancel')
    await page.evaluate(() => {
      window.pluginError = null
    })
    const ink = previewPlugin('recognition')
    await showFile({ ...ink, id: 'legacy:handwriting', capability: 'handwriting', access: ['ink.strokes'], protocol: 'strokes/1', format: 1, settings: [], signed: false })
    assert.match(await pluginDialog.innerText(), /旧版文件已核验/)
    assert.doesNotMatch(await pluginDialog.innerText(), /签名已验证|来源未验证/)
    await dialogAction('preview')
    await removePlugin('legacy:handwriting')
    await showFile(ink)
    await dialogAction('preview')
    await control(ink.id, 'disable').click()
    await control(ink.id, 'enable').click()
    await control(ink.id, 'settings').click()
    const inkMode = pluginDialog.getByRole('combobox', { name: '手写转换方式' })
    assert.equal(await inkMode.inputValue(), 'prompt')
    for (const mode of ['auto', 'off', 'prompt']) {
      await inkMode.selectOption(mode)
      await inkMode.locator('option[value="' + mode + '"]:checked').waitFor({ state: 'attached' })
      assert.equal(await inkMode.inputValue(), mode)
      assert.equal((await saved()).editor.hints, false)
    }
    await dialogAction('done')
    await nav(3)
    assert.equal(await page.getByText('画笔手写识别').count(), 0)
    await nav(5)
    await removePlugin(ink.id)
    assert.equal(await page.locator('.plugin-controls,.plugin-empty').count(), 0)
    console.log('通过插件来源与更新、独立设置窗口、切换、卸载后隐藏和旧包兼容')
    await nav(3)
    const rotate = page.getByRole('switch', { name: '圈注与序号自动换色' })
    assert.equal((await saved()).editor.cycleNoteColors, true)
    await rotate.click()
    assert.equal((await saved()).editor.cycleNoteColors, false)
    await page.locator('.hub-palette button').nth(1).click()
    assert.equal((await saved()).editor.cycleNoteColors, false)
    await rotate.click()
    assert.equal((await saved()).editor.cycleNoteColors, true)
    assert.equal((await saved()).editor.ink, 1)
    await click('.font-picker')
    assert.equal((await saved()).editor.face, 'Consolas')
    await page.locator('.orderstrip .handle').first().press('ArrowRight')
    assert.equal((await saved()).editor.order[1], 'move')
    await checkToolOrder(page)
    await nav(2)
    const auto = page.getByRole('switch',{name:'常驻智能吸附'})
    await auto.click()
    assert.equal((await saved()).editor.autoSnap,true)
    await nav(3)
    const first = page.getByLabel('框选后首选工具',{exact:true})
    await first.selectOption('pen:text')
    assert.deepEqual((await saved()).editor.startTool,{tool:'pen',variant:'text'})
    await click('[data-edit-ring]')
    const slots = page.locator('.ring-cell')
    assert.equal(await slots.count(),8)
    assert.ok(await slots.first().locator('svg').count())
    await slots.nth(2).click()
    await page.locator('.ring-options select').first().selectOption('color')
    await click('.ring-color')
    await page.locator('.color-pop input[aria-label=HEX]').fill('#315fac')
    await page.locator('.apply-ink[data-changed=true] svg').waitFor()
    assert.equal(await page.locator('.hue-dial canvas').count(),1)
    assert.equal(await page.locator('.hue-handle').evaluate(el=>getComputedStyle(el).borderTopColor),'rgb(255, 255, 255)')
    await click('.apply-ink')
    for(const cancel of ['right','outside','esc','x']){
      await click('.ring-color')
      await page.locator('.apply-ink[data-changed=false]').waitFor()
      await page.locator('.color-pop input[aria-label=HEX]').fill('#00dd98')
      await page.locator('.apply-ink[data-changed=true]').waitFor()
      if(cancel==='x') await click('.dismiss-ink')
      if(cancel==='right') await page.locator('.apply-ink').click({button:'right'})
      if(cancel==='outside') await page.mouse.click(20,20)
      if(cancel==='esc') await page.keyboard.press('Escape')
      await page.locator('.color-pop').waitFor({state:'detached'})
      assert.equal(await page.locator('.ring-cell').count(),8,cancel)
      assert.equal((await saved()).editor.ring[2].color,'#315fac')
      assert.deepEqual(await page.evaluate(()=>window.recentColors),[0x315fac])
    }
    await slots.nth(4).click()
    await page.locator('.ring-options select').last().selectOption('arrow:polyline')
    assert.deepEqual((await saved()).editor.ring[2],{kind:'color',color:'#315fac'})
    assert.deepEqual((await saved()).editor.ring[4],{kind:'tool',choice:{tool:'arrow',variant:'polyline'}})
    await page.keyboard.press('Escape')
    await page.locator('.ring-editor').waitFor({state:'detached'})
    assert.equal(await page.locator('.hub-palette button').count()>=6,true)
    await page.locator('.hub-palette button').nth(1).dblclick()
    await page.locator('.ink-recent button[title="#315fac"]').waitFor()
    assert.equal(await page.locator('.ink-recent > *').count(),10)
    assert.equal(await page.locator('.ink-options input[type=range]').count(),2)
    await page.locator('.hue-dial').click({position:{x:64,y:9}})
    await page.keyboard.press('Escape')
    await page.locator('.color-pop').waitFor({state:'detached'})
    await first.selectOption('move')
    await nav(2)
    await auto.click()
    await nav(3)
    console.log('通过默认工具、常驻吸附、中键混排和原有色板共存')
    const pen = page.locator('[data-item="pen"] select')
    assert.equal(await page.locator('.orderstrip select').count(), 3)
    await pen.click()
    await pen.locator('option[value=voice]').click()
    await page.locator('[data-item=pen] .handle[title="圈注 · 语音"]').waitFor()
    await page.locator('[data-item="arrow"] select').selectOption('polyline')
    await page.locator('[data-item="count"] select').selectOption('text')
    await nav(4)
    await nav(3)
    assert.deepEqual((await saved()).editor.toolVariants, { pen: 'voice', arrow: 'polyline', count: 'text' })
    assert.equal(await pen.inputValue(), 'voice')
    assert.equal(await pen.getAttribute('title'), '圈注 · 语音')
    const penHandle = page.locator('[data-item=pen] .handle')
    await penHandle.press('ArrowRight')
    await page.getByRole('button', { name: '隐藏圈注 · 语音', exact: true }).click()
    assert.equal((await saved()).editor.invisible.includes('pen'), true)
    await page.getByRole('button', { name: '显示圈注 · 语音', exact: true }).click()
    assert.equal((await saved()).editor.toolVariants.pen, 'voice')
    await search.fill('折线箭头')
    assert.equal(await page.locator('.orderstrip select').count(), 3)
    await search.press('Escape')
    console.log('通过工具排序长按、双向拖动、跨行放置、中断取消及默认子工具保存')
    await nav(4)
    await click('.pick-folder')
    assert.equal((await saved()).editor.folder, '')
    await page.evaluate(() => (window.testFolder = 'E:\\我的截图'))
    await click('.pick-folder')
    assert.equal((await saved()).editor.folder, 'E:\\我的截图')
    await click('.edit-folder')
    const pathEntry = page.locator('.folder-edit input')
    await pathEntry.fill('D:\\Image')
    await pathEntry.press('Enter')
    assert.equal((await saved()).editor.folder, 'D:\\Image')
    await page.getByRole('switch', { name: '智能粘贴' }).click()
    assert.equal((await saved()).editor.autoPaste, false)
    await page.getByRole('switch', { name: '给 AI 助手附上文字' }).click()
    assert.equal((await saved()).editor.agentText, false)
    assert.equal((await saved()).editor.agentReplay, true)
    assert.equal((await saved()).editor.includeAudio, false)
    await page.getByRole('switch', { name: '自动附上标注回放' }).click()
    await page.getByRole('switch', { name: '实况包含原声' }).click()
    assert.equal((await saved()).editor.agentReplay, false)
    assert.equal((await saved()).editor.includeAudio, true)
    await nav(5)
    const voiceSettings = page.getByRole('button', {name:'插件设置 · SenseVoice'})
    assert.equal(await page.locator('.micbox,.voice-dict').count(), 0)
    await click('[data-action="components"]')
    await click('[data-voice="install"]')
    await voiceSettings.click()
    await page.getByLabel('识别语言').selectOption('yue')
    await page.getByLabel('录音方式').selectOption('hold')
    const mic = page.locator('.micbox select')
    await mic.selectOption('mic')
    const beforeMenu = page.viewportSize()
    await page.setViewportSize({ width: 760, height: 560 })
    await mic.click()
    const bounds = await mic.evaluate((el) => {
      const option = el.selectedOptions[0]
      const rect = option.getBoundingClientRect()
      const text = el.querySelector('selectedcontent')
      return {
        inside: rect.width > 0 && rect.left >= 0 && rect.right <= innerWidth && rect.bottom <= innerHeight &&
          option.scrollWidth <= option.clientWidth + 1,
        singleLine: el.scrollHeight <= el.clientHeight + 1 && el.scrollWidth <= el.clientWidth + 1,
        readable: text.clientWidth > 0 && text.textContent === option.text && el.title === option.text &&
          text.getBoundingClientRect().right <= el.nextElementSibling.getBoundingClientRect().left,
      }
    })
    assert.deepEqual(bounds, { inside: true, singleLine: true, readable: true }, '长设备名不能超出下拉框或盖住箭头')
    await page.keyboard.press('Escape')
    await page.setViewportSize(beforeMenu)
    assert.equal((await saved()).editor.recordMode, 'hold')
    assert.deepEqual((await saved()).editor.voice, { language: 'yue', device: 'mic', dictionary: [] })
    const testButton = page.getByRole('button', { name: '试录', exact: true })
    assert.equal(await testButton.evaluate((node) => node.offsetWidth === node.offsetHeight), true)
    await testButton.click()
    assert.equal(await mic.isDisabled(), true)
    assert.equal(await page.getByRole('meter').getAttribute('aria-valuenow'), '75')
    await click('[data-mic-test]')
    await page.locator('[data-phase="playing"]').waitFor()
    assert.equal(await page.getByRole('meter').getAttribute('aria-valuenow'), '50')
    await page.evaluate(() => window.finishTest())
    await page.locator('[data-phase="idle"]').waitFor()
    assert.equal(await mic.isDisabled(), false)
    await page.evaluate(() => {
      window.noSound = true
    })
    await click('[data-mic-test]')
    assert.match(await page.getByRole('alert').innerText(), /没有检测到声音/)
    await page.evaluate(() => {
      window.noSound = false
    })
    await click('[data-mic-test]')
    await dialogAction('done')
    await nav(4)
    assert.deepEqual(await page.evaluate(() => window.micCalls.slice(-5)), [
      'mic',
      'stop',
      'mic',
      'mic',
      'cancel',
    ])
    await nav(5)
    await voiceSettings.click()
    await page.getByRole('button', { name: '复制提示词' }).click()
    assert.match(await page.evaluate(() => window.promptText), /terms\.txt.*\n.*256.*128.*\nGitHub\nVoXnip=/)
    await page.locator('.dropzone').evaluate((el) => {
      const dataTransfer = new DataTransfer()
      dataTransfer.items.add(
        new File(['# 词表\r\n- GitHub\r\nGitHub\nVoXnip=沃克斯尼普|vo x nip'], 'terms.md')
      )
      const outside = new DragEvent('drop', { dataTransfer, bubbles: true, cancelable: true })
      document.body.dispatchEvent(outside)
      if (!outside.defaultPrevented) throw Error('把词典拖到导入区外，设置窗口不能打开文件')
      el.dispatchEvent(new DragEvent('drop', { dataTransfer, bubbles: true, cancelable: true }))
    })
    await page.waitForFunction(() => window.saved.editor.voice.dictionary.length === 2)
    const words = ['GitHub', 'VoXnip=沃克斯尼普|vo x nip']
    const add = (text) =>
      page
        .locator('.dict input')
        .setInputFiles({ name: 'terms.txt', mimeType: 'text/plain', buffer: Buffer.from(text) })
    for (const bad of [
      'new\nWord=a|',
      'x'.repeat(129),
      Array.from({ length: 255 }, (_, i) => 'Item' + i).join('\n'),
    ]) {
      await add(bad)
      await page.locator('.dict [role="alert"]').waitFor()
      assert.deepEqual((await saved()).editor.voice.dictionary, words)
    }
    await add('Codex')
    await page.getByRole('button', { name: '移除 Codex' }).click()
    assert.deepEqual((await saved()).editor.voice, { language: 'yue', device: 'mic', dictionary: words })
    await page.setViewportSize({ width: 660, height: 480 })
    const longTerm = 'A'.repeat(128)
    await add(longTerm)
    const remove = page.getByRole('button', { name: '移除 ' + longTerm })
    await remove.waitFor()
    assert.equal(await page.locator('.hub-scroll').evaluate((el) => el.scrollWidth <= el.clientWidth), true)
    await remove.click()
    await page.setViewportSize({ width: 1060, height: 736 })
    console.log('通过教程、操作提示、Codex 附文、试录回放与离开取消、词典导入及错误回退')
    await dialogAction('done')
    await page.locator('[data-voice="uninstall"]').waitFor()
    await click('[data-voice="uninstall"]')
    await click('[data-voice="confirm"]')
    await voiceSettings.waitFor({state:'detached'})
    assert.equal(await page.locator('.micbox,.voice-dict').count(), 0)
    assert.equal(await page.evaluate(() => window.voiceInstalled), false)
    const agent = previewPlugin('qwen')
    const agentNav = page.getByRole('button', { name: 'Agent 设置', exact:true })
    assert.equal(await agentNav.count(), 0)
    await file(agent)
    await page.evaluate(() => {window.fetchError = 'agentUnpublished'})
    const officialIds = Object.keys(require('./official-plugins.json'))
    assert.deepEqual([...officialIds].sort(),['palette','qwen','recognition','redact','stitch','table','translate'])
    const tiles = page.locator('.market-tile')
    assert.equal(await tiles.count(),officialIds.length)
    assert.deepEqual(await tiles.evaluateAll(nodes => nodes.map(n=>n.dataset.market).sort()),officialIds.sort())
    assert.equal(await tiles.evaluateAll(nodes => nodes.every(n=>n.scrollWidth<=n.clientWidth+1)),true)
    for(const id of officialIds.filter(k=>k!=='qwen')){
      await click('[data-market="'+id+'"]')
      await page.getByRole('button',{name:'从本地包安装'}).waitFor()
      await page.locator('[data-market-install]').waitFor()
      await page.keyboard.press('Escape')
    }
    await click('[data-action="get-agent"]')
    await click('[data-market-install]')
    await page.getByText('暂未发布，请导入离线插件包').waitFor()
    await page.keyboard.press('Escape')
    await showFile({...agent,version:'0.1.0'})
    await dialogAction('preview')
    await file(agent)
    await click('[data-action="get-agent"]')
    await page.getByText('0.1.0 → '+agent.version,{exact:false}).waitFor()
    await page.evaluate(() => {window.fetchError = null; window.modelError = 'runtimeTerms'})
    await click('[data-market-install]')
    await dialogAction('preview')
    await agentNav.click()
    await page.locator('[data-model-state=runtimeTerms]').waitFor()
    const runtime = require('../plugins/qwen/runtime-terms.json')
    const preview = async (file) => {
      if (process.env.VOXNIP_MODEL_PREVIEW) {
        await page.screenshot({ animations: 'disabled', path: path.join(process.env.VOXNIP_MODEL_PREVIEW, file + '.png') })
      }
    }
    assert.equal(await page.locator('[data-runtime-review],.runtime-copy,[data-recheck-model]').count(), 0)
    assert.equal(await page.locator('[data-model-download]').innerText(), '下载模型')
    for (const code of ['en', 'ja', 'ko', 'es', 'fr', 'zh']) {
      await nav(0)
      await lang(code)
      for (const [width, height, glass] of [[660, 480, false], [1060, 736, true]]) {
        await page.setViewportSize({ width, height })
        const appearance = page.locator('.hub-scroll .segment')
        await appearance.nth(0).locator('button').nth(glass ? 2 : 1).click()
        await appearance.nth(1).locator('button').nth(glass ? 1 : 2).click()
        await nav(6)
        await page.locator(glass ? '.native-glass' : '.solid').first().waitFor()
        if (code === 'zh' && glass) await preview('agent-before-download')
        await click('[data-model-download]')
        const terms = page.locator('dialog .runtime-copy')
        await terms.waitFor()
        assert.equal(await page.locator('dialog .runtime-intro').innerText(), runtime.intro[code])
        assert.equal(await terms.locator('h3').innerText(), runtime.title[code])
        assert.deepEqual(await terms.locator('p').allTextContents(), runtime.body[code].split('\n\n'))
        assert.equal(await page.locator('[data-runtime-defer]').innerText(), runtime.skip[code])
        const clipped = await page.locator('dialog,.plugin-body,.runtime-copy,.runtime-actions,.hub-scroll').evaluateAll((els) =>
          els.filter((e) => e.scrollWidth > e.clientWidth + 1 || (!e.matches('.runtime-copy,.hub-scroll') && e.scrollHeight > e.clientHeight + 1))
            .map((e) => e.className))
        assert.deepEqual(clipped, [], code + ' ' + width + ' 首次使用弹窗溢出')
        if (code === 'zh') await preview(glass ? 'agent-consent-glass' : 'agent-consent-solid')
        await terms.evaluate((el) => { el.scrollTop = el.scrollHeight })
        assert(await page.locator('[data-runtime-accept]').isVisible())
        if (glass) await page.keyboard.press('Escape')
        else await click('[data-runtime-defer]')
        await terms.waitFor({ state: 'detached' })
        await nav(0)
      }
    }
    await nav(6)
    assert.deepEqual(await page.evaluate(() => window.modelCalls), ['status'])
    await page.evaluate(() => { window.afterConsent = 'termsStorage' })
    await click('[data-model-download]')
    await click('[data-runtime-accept]')
    await page.getByText(runtime.error.zh).waitFor()
    await page.evaluate(() => { window.afterConsent = 'missing' })
    await click('[data-model-download]')
    await click('[data-runtime-accept]')
    await page.locator('[data-model-state="ready"]').waitFor()
    assert.deepEqual(await page.evaluate(() => window.modelCalls), ['status', 'acceptRuntime', 'acceptRuntime', 'download'])
    await page.evaluate(() => {window.modelError = 'runtimeLocal'; window.afterConsent = ''; window.modelCalls = []})
    await click('[data-recheck-model]')
    await page.locator('[data-model-use]').waitFor()
    for (const code of ['en', 'fr', 'ja', 'ko', 'es', 'zh']) {
      await nav(0)
      await lang(code)
      await nav(6)
      if (code === 'zh') await preview('agent-local-model')
      await click('[data-model-use]')
      await page.locator('.runtime-copy').waitFor()
      assert.equal(await page.locator('dialog .runtime-intro').innerText(), runtime.intro[code])
      if (code !== 'zh') assert.doesNotMatch(await page.locator('dialog').innerText(), /同意并使用|首次使用本地模型/)
      await dialogAction('done')
    }
    assert.equal(await page.locator('[data-model-use]').innerText(), '使用模型')
    assert.equal(await page.locator('[data-model-download]').count(), 0)
    assert.equal(await page.evaluate(() => window.modelCalls.includes('acceptRuntime')), false)
    await click('[data-model-use]')
    assert.equal(await page.locator('[data-runtime-accept]').innerText(), '同意并使用')
    await click('[data-runtime-accept]')
    await page.locator('[data-model-state="ready"]').waitFor()
    assert.deepEqual(await page.evaluate(() => window.modelCalls), ['status', 'acceptRuntime'])
    await page.evaluate(() => { window.modelError = 'runtimeLocal'; window.afterConsent = 'missing' })
    await click('[data-recheck-model]')
    await click('[data-model-use]')
    await click('[data-runtime-accept]')
    await page.locator('[data-model-state="missing"]').waitFor()
    assert.equal(await page.evaluate(() => window.modelCalls.includes('download')), false, '校验前本地文件消失不能自动下载')
    await page.evaluate(() => {window.modelError = 'noSpace'})
    await click('[data-recheck-model]')
    await page.locator('[data-model-state="noSpace"]').waitFor()
    await page.evaluate(() => {window.modelError='network'})
    await click('[data-recheck-model]')
    await page.locator('[data-model-state="network"]').waitFor()
    await page.evaluate(() => {window.modelError='missing'})
    await click('[data-recheck-model]')
    await page.locator('[data-model-state="missing"]').waitFor()
    assert.equal(await page.evaluate(() => window.modelCalls.includes('download')), false)
    await click('[data-model-download]')
    await page.locator('[data-model-state="ready"]').waitFor()
    await click('[data-test-compact]')
    await page.locator('[data-diagnostic=passed]').waitFor()
    await page.evaluate(() => { window.modelError='startup' })
    await click('[data-test-compact]')
    await page.locator('[data-diagnostic=startup]').waitFor()
    await page.evaluate(() => { window.modelError='' })
    await page.getByRole('switch',{name:'仅使用处理器'}).click()
    await page.getByRole('switch',{name:/Compact/}).click()
    assert.equal(await page.locator('[data-test-compact]').isDisabled(),true)
    await page.getByRole('combobox',{name:'翻译为'}).selectOption('ja')
    await nav(5)
    assert.equal(await control(agent.id, 'settings').count(), 0)
    await control(agent.id, 'disable').click()
    await agentNav.click()
    await page.getByRole('button',{name:'启用',exact:true}).click()
    await page.locator('[data-model-state="ready"]').waitFor()
    assert.equal(await page.getByRole('combobox',{name:'翻译为'}).inputValue(),'ja')
    assert.equal(await page.getByRole('switch',{name:/Compact/}).getAttribute('aria-checked'),'false')
    await nav(5)
    await removePlugin(agent.id)
    assert.equal(await agentNav.count(),0)
    await search.fill('翻译为')
    assert.equal(await page.locator('.hub-row:visible').count(),0)
    await nav(5)
    await showFile({...agent, id:'example.qwen',official:false,signed:false,publisher:'Reader'})
    await dialogAction('preview')
    await dialogAction('risk')
    assert.equal(await agentNav.count(),0,'同名社区包不能注册 Agent 一级页面')
    await removePlugin('example.qwen')
    console.log('通过 Agent 安装、六语首次确认、取消、已有模型、缺模型、下载中断、空间不足、停用与恢复、卸载和同名插件隔离')
    await search.fill('智能粘贴')
    await page.getByRole('switch', { name: '智能粘贴' }).click()
    assert.equal((await saved()).editor.autoPaste, true)
    await search.fill('  字号   默认 ')
    assert.equal(await page.locator('.hub-row:visible').count(), 1)
    await search.fill('马赛克')
    assert.deepEqual((await page.locator('.hub-row:visible select').evaluateAll(nodes=>nodes.map(n=>n.getAttribute('aria-label')))).sort(),['框选后首选工具','默认遮挡方式'].sort())
    await search.fill('Compact')
    assert.equal(await page.getByRole('switch',{name:/Compact/}).count(),0)
    await nav(5)
    assert.equal(await search.inputValue(), '')
    console.log('通过跨分类搜索、别名匹配、就地修改及 Esc 返回')
    await click('.hub-foot .primary')
    assert.equal(await page.evaluate(() => window.calls.at(-1)), 'capture')
    assert.deepEqual(errors, [])
    await page.goto(pathToFileURL(path.join(__dirname, 'dist', 'web', 'index.html')).href + '?elevated')
    assert.equal(await page.locator('.run-level').textContent(), 'Administrator')
    assert.equal(await tour.count(), 0, '已完成教程时不再弹出')
    await lang('zh')
    assert.equal(await page.locator('.run-level').textContent(), '管理员')
    await search.fill('教程')
    await click('[data-replay]')
    await tour.waitFor()
    await page.keyboard.press('Control+f')
    await tour.waitFor({ state: 'detached' })
    assert.equal(await search.evaluate((node) => node === document.activeElement), true)
    assert.deepEqual(errors, [])
    console.log('通过快捷键录入、去重、上限、取消、失败回退及截图入口')
  } finally {
    await browser.close()
  }
}
test().catch((error) => {
  console.error(error)
  process.exitCode = 1
})
