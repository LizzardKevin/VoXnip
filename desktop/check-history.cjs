// Offline settings test. All captures, Windows calls and clipboard actions
// are synthetic. The Rust history tests cover actual disk and account protection.
const assert = require('node:assert/strict')
const path = require('node:path')
const { pathToFileURL } = require('node:url')
const { createRequire } = require('node:module')
const { chromium } = createRequire(path.resolve(__dirname, '../prototype/package.json'))('playwright-core')

async function verify() {
  const browser = await chromium.launch()
  try {
    const page = await browser.newPage({ offline: true })
    page.setDefaultTimeout(5000)
    const errors = []
    page.on('pageerror', (error) => errors.push(error.message))
    await page.addInitScript((editor) => {
      const params = new URL(location.href).searchParams
      editor.tourDone = true
      window.saved = { editor, theme: params.get('theme'), material: params.get('material'),
        language: params.get('lang'), size: 'compact', brand: 'WeChat', additional: [],
        mouse: [false, false, false], shortcut: 'Alt + A' }
      window.calls = []
      window.entries = Array.from({ length: 50 }, (_, i) => ({
        id: 50 - i, created: Date.now() - 60000 * i, editable: i % 2 === 0,
        width: 800 + i, height: 450,
      }))
      window.__TAURI__ = { core: { async invoke(name, args) {
        window.calls.push([name, args])
        switch (name) {
          case 'preferences': return { settings: window.saved, plugins: [], version: 'test',
            systemLanguage: 'en', startup: 'off', defaultFolder: 'X:\\Pictures' }
          case 'save_settings': window.saved = args.settings; return
          case 'set_glass': return args.enabled
          case 'history_list': return { entries: window.entries, stitch: true }
          case 'history_image': {
            const canvas = document.createElement('canvas')
            canvas.width = 320
            canvas.height = 180
            const ctx = canvas.getContext('2d')
            ctx.fillStyle = 'hsl(' + args.id * 25 + ' 42% 45%)'
            ctx.fillRect(0, 0, 320, 180)
            ctx.fillStyle = 'white'
            ctx.font = '20px sans-serif'
            ctx.fillText(String(args.id), 12, 30)
            return new Promise((resolve) => canvas.toBlob((blob) => resolve(blob.arrayBuffer())))
          }
          case 'history_action':
            if (args.op === 'delete') window.entries = window.entries.filter((e) => e.id !== args.ids[0])
            if (args.op === 'copy' && window.changed) throw 'changed'
            return
        }
      } } }
    }, require('./editor.json'))
    for (const lang of ['zh', 'en', 'fr', 'ja', 'ko', 'es']) {
      for (const [width, height, theme, material] of [[660, 480, 'light', 'solid'], [1060, 736, 'dark', 'glass']]) {
        await page.setViewportSize({ width, height })
        const file = pathToFileURL(path.join(__dirname, 'dist/web/index.html'))
        file.search = new URLSearchParams({ theme, material, lang })
        await page.goto(file.href)
        await page.locator('nav button').nth(4).click()
        const menu = page.locator('.hub-scroll select').first()
        assert.equal(await menu.inputValue(), 'final')
        for (const mode of ['off', 'editable']) {
          await menu.selectOption(mode)
          await page.waitForFunction((m) => window.saved.editor.history === m, mode)
        }
        assert.equal(await page.evaluate(() => window.calls.some(([c]) => c.startsWith('history_'))), false)
        await page.locator('[data-action="history"]').click()
        await page.locator('.history-preview img').waitFor()
        await page.locator('.history-thumb img').first().waitFor()
        const count = await page.evaluate(() => window.calls.filter(([c]) => c === 'history_image').length)
        assert(count > 1 && count < 50)
        const overflow = await page.locator('.history-view,.history-stage,.history-list,.history-actions,.plugin-dialog,.plugin-body,.menu-select select')
          .evaluateAll((nodes) => nodes.filter((n) => n.scrollWidth > n.clientWidth + 1).map((n) => n.className))
        assert.deepEqual(overflow, [], lang + ' ' + width)
        if (process.env.VOXNIP_HISTORY_PREVIEW && lang === 'zh') {
          await page.screenshot({ path: path.join(process.env.VOXNIP_HISTORY_PREVIEW, 'history-' + width + '.png') })
        }
        const click = (action) => page.locator('[data-history=' + action + ']').click()
        await click('edit')
        const rows = page.locator('.history-list > div')
        await rows.nth(1).locator('button').first().click()
        assert.equal(await page.locator('[data-history=edit]').count(), 1)
        if (lang === 'zh') assert.equal(await page.locator('[data-history=edit]').getAttribute('title'), '添加标注')
        await click('copy')
        await click('save')
        await click('pin')
        const check = page.locator('.history-check')
        await check.nth(2).click()
        assert(await page.locator('[data-history=stitch]').isDisabled())
        await check.nth(0).click()
        await click('stitch')
        await click('delete')
        await page.keyboard.press('Escape')
        assert.equal(await rows.count(), 50)
        await click('delete')
        if (lang !== 'zh') assert.doesNotMatch(await page.locator('.history-view').innerText(), /取消|确认删除|删除这条截图记录/)
        await click('confirm')
        await page.waitForFunction(() => window.entries.length === 49)
        assert.deepEqual(await page.evaluate(() => window.calls.filter(([c]) => c === 'history_action').map(([, a]) => [a.op, a.ids])),
          [['edit', [50]], ['copy', [49]], ['save', [49]], ['pin', [49]], ['stitch', [48, 50]], ['delete', [50]]])
        await page.keyboard.press('Escape')
        await page.locator('.history-view').waitFor({ state: 'detached' })
      }
    }
    assert.deepEqual(errors, [])
    console.log('截图历史通过六语、深浅色、两档窗口、操作顺序及按需加载检查。')
  } finally {
    await browser.close()
  }
}
verify().catch((error) => { console.error(error); process.exitCode = 1 })
