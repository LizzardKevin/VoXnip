// The tray menu and both settings windows use the same outlined B2 artwork.
const fs = require('node:fs')
const path = require('node:path')
module.exports = fs.readFileSync(path.join(__dirname,'VoXnip.svg'),'utf8')
  .replaceAll('#271C18','var(--fg, #fff)')
  .replaceAll('#F14D1F','var(--icon-accent, #ff8159)')
  .trim()
