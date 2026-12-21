// Render only the local fixture with Playwright's own Chromium, one frame per timestamp.
const {chromium}=require('playwright-core');
const {pathToFileURL}=require('node:url');
const {join}=require('node:path');
const fs=require('node:fs');
(async()=>{
 const dest=process.argv[2];
 const browser=await chromium.launch({headless:true});
 try {
  const page=await browser.newPage({viewport:{width:1080,height:1440},offline:true});
  await page.goto(pathToFileURL(join(__dirname,'trail.html')).href);
  await page.evaluate(()=>document.fonts.ready);
  for(let i=0;i<90;i++){
   await page.evaluate(t=>window.seek(t),i*1000/30);
   const png=await page.screenshot({path:join(dest,'shot'+String(i).padStart(3,'0')+'.png')});
   if(i===81) fs.writeFileSync(join(dest,'cover.png'),png);
  }
 }finally{await browser.close();}
})();
