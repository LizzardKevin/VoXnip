// node tools/demo/native/material.cjs <empty directory> · Playwright Chromium, 1040 × 620
// Only the documents behind the native editor. No app UI is drawn here.
const {chromium}=require('../../../prototype/node_modules/playwright-core')
const fs=require('node:fs')
const path=require('node:path')
const out=path.resolve(process.argv[2])
fs.mkdirSync(out,{recursive:true})
if(fs.readdirSync(out).length) throw new Error('Use an empty output directory.')
// Source text for the editable note and the two local speech fixtures.
// The recognizers and the language model supply all results at capture time.
const input={
  compact:'星期天一大早，鹈鹕骑着单车去参加一年一度的海滨骑行。为了不错过沿途的风景，它特意放慢了速度。骑到半路的时候，它还停了下来，请身后的车队给一群过马路的小鸭子让路。没想到，等它终于骑到终点，鸭妈妈已经带着孩子们在为它加油了。',
  speech:['标题再大一点。','按钮换成蓝色。'],
  crop:{x:60,y:54,width:920,height:380}
}
const view={width:1040,height:620}
const pelican=fs.readFileSync(path.join(__dirname,'../pelican.svg')).toString('base64')
const paper={
voice:`<small>WEEKEND RIDE　 /　 03</small><h1>Pelican Pedal</h1><p>Two wheels, one pelican and a seaside loop.<br>Meet us by the pier this Sunday.</p><button>Join the ride　↗</button>`,
compact:`<small>WEEKEND RIDE　 /　 03</small><h2>Pelican Pedal　<span>·　Ride notes</span></h2>`,
ocr:`<small>WEEKEND RIDE　 /　 03</small><h2>Pelican Pedal</h2><div class="line"></div><div class="info">Rider number</div><div class="id">PELICAN 2048</div><div class="line"></div><div class="info">Sunday　 /　 08:30　 /　 Pier 3</div>`}
;(async()=>{
  const browser=await chromium.launch({headless:true})
  try{
    const page=await browser.newPage({viewport:view,offline:true})
    for(const [key,content] of Object.entries(paper)){
      await page.setContent(`<!DOCTYPE html><meta charset=utf-8><style>
      *{box-sizing:border-box}body{margin:0;background:linear-gradient(120deg,#93b6c1,#b7d5d6 36%,#eee4d5 70%,#bfd6d0);font-family:"Segoe UI";color:#153c45;height:620px;display:flex}
      article{position:absolute;display:flex;left:60px;top:54px;width:920px;height:380px;background:#fffcf3;box-shadow:0 18px 55px #12334236}
      main{width:620px;padding:36px 44px}small{font-size:14px;letter-spacing:3px;font-weight:700;color:#347978}
      aside{width:300px;background:url(data:image/svg+xml;base64,${pelican}) center 60px / auto 282px no-repeat,linear-gradient(#85d8ea 50%,#f5b779 50%)}
      h1{margin:31px 0 30px;font:700 51px/1.1 Georgia;letter-spacing:-2px}p{margin:0 0 29px;font-size:21px;line-height:1.55;color:#45656b}
      button{background:#16524f;border:0;color:white;font-weight:600;font:600 19px "Segoe UI";padding:13px 26px;border-radius:27px}
      h2{margin:15px 0;font-size:38px;letter-spacing:-1px}span{font-weight:400;font-size:28px}
      .line{height:1px;background:#c3d5ce;margin:19px 0}.info{font-size:23px;color:#406867}
      .id{font-size:46px;font-weight:650;letter-spacing:2px;margin:4px 0}
      </style><article><aside></aside><main>${content}</main></article>`)
      await page.screenshot({path:path.join(out,key+'.png')})
    }
    fs.writeFileSync(path.join(out,'inputs.json'),JSON.stringify(input,null,2))
  }finally{await browser.close()}
})()
