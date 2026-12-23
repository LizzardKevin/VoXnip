// A disposable, offline Chromium editor. Returns only counts and MIME types.
const { chromium } = require('../../prototype/node_modules/playwright-core')
const { createInterface } = require('node:readline')
const answer = (value) => process.stdout.write(value + '\n')

async function main() {
  const server = await chromium.launchServer({
    headless: false,
    executablePath: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH,
    args: ['--force-renderer-accessibility', '--window-size=560,430', '--disable-background-networking'],
  })
  try {
    const browser = await chromium.connect(server.wsEndpoint())
    const page = await browser.newPage({ viewport: null, offline: true })
    await page.setContent(`<!doctype html><html lang="zh">
    <meta charset="utf-8"><title>VoXnip verification</title>
    <style>
      body{background:#182337;color:#dde7f6;font:15px/1.5 "Microsoft YaHei UI",sans-serif;margin:20px}
      div,input,button{border:1px solid #7791b1;border-radius:5px;background:#263952;color:white;padding:9px;display:block;margin:6px 0}
      :focus{outline:2px solid #95cfec}
    </style>
    <body><b>VoXnip · 本机粘贴验证</b>
      <div id="draft" contenteditable="true" role="textbox" class="ProseMirror"></div>
      <div id="plain" contenteditable="true"></div>
      <input id="text" type="text"><input id="secret" type="password">
      <button id="button">按钮</button>
      <script>
        window.samples=[]
        addEventListener("paste",e=>{
          e.preventDefault()
          const data=e.clipboardData
          samples.push(e.target.id+":"+data.files.length+":"+(Array.from(data.files,f=>f.type).join(",")||"-"))
        },true)
        addEventListener("keydown",e=>{if(e.key==="Enter")samples.push("unexpected-enter")})
      </script>
    </body></html>`)
    answer('pid:' + server.process().pid)
    const lines = createInterface({ input: process.stdin })
    for await (const command of lines) {
      if (command === 'exit') break
      if (command === 'agent') {
        answer(await page.evaluate(() => {
          const draft = document.getElementById('draft').textContent
          const missing = ['原有草稿', '蓝色', '16px', '24px', '1.', '2.'].filter((part) => !draft.replaceAll(' ', '').includes(part))
          return missing.length ? 'missing' : 'complete'
        }))
        continue
      }
      if (command === 'note') {
        answer(await page.evaluate(() => {
          const value = ['draft','plain'].map(id => document.getElementById(id).textContent).join('')
          if (value.includes('brief.md') || /[A-Z]:\\/.test(value)) return 'path-leak'
          if (['按钮', '蓝色', '文字'].every(word => value.includes(word))) return 'voice'
          return !value ? 'empty' : value === '图①请调整\u2028VoXnip 透明度' ? 'exact' : 'mismatch'
        }))
        continue
      }
      if (command === 'read') {
        answer(await page.evaluate(() => samples.join(',') || 'none'))
        continue
      }
      const [id, mode] = command.split(' ')
      if (!['draft', 'plain', 'text', 'secret', 'button'].includes(id)) throw Error('unexpected element')
      if (mode !== 'passive') await page.bringToFront()
      answer(
        await page.evaluate(
          ({ id, mode }) => {
            if (mode !== 'passive') {
              samples = []
              for (const target of ['draft', 'plain']) document.getElementById(target).textContent = ''
            }
            const el = document.getElementById(id)
            if (mode === 'agent') el.textContent = '原有草稿 '
            el.focus()
            if (el.isContentEditable) {
              const range = document.createRange()
              range.selectNodeContents(el)
              range.collapse(false)
              const selection = getSelection()
              selection.removeAllRanges()
              selection.addRange(range)
            }
            return document.activeElement.id
          },
          { id, mode }
        )
      )
    }
    await browser.close()
  } finally {
    await server.close()
  }
}
main().catch((error) => {
  console.error(error.message)
  process.exitCode = 1
})
