// Use a fresh build directory. Substitute a synthetic frame, virtual display
// and inactive keyboard for OS input. Never run the desktop entry point.
const fs = require('node:fs')
const path = require('node:path')
const { execFileSync } = require('node:child_process')
const assert = require('node:assert/strict')

module.exports = (root, work) => {
  const source = fs.mkdtempSync(path.join(work, 'isolated-'))
  for (const part of ['desktop/src-tauri', 'desktop/media', 'desktop/plugin-host', 'desktop/updater',
    'desktop/editor.json', 'desktop/dist', 'prototype/themes.json', 'prototype/settings.css', 'plugins/voxnip-release-1.pub']) {
    fs.cpSync(path.join(root, part), path.join(source, part), {recursive: true,
      filter: p => !['target','gen','node_modules','Data'].includes(path.basename(p))})
  }
  const base = path.join(source, 'desktop/src-tauri/src/overlay')
  const patch = (file, from, to) => {
    const target = path.join(base, file)
    const input = fs.readFileSync(target, 'utf8')
    const output = input.replace(from, to)
    assert.notEqual(input, output, file)
    fs.writeFileSync(target, output)
  }
  patch('graphics.rs', /    unsafe fn read_screen[\s\S]*?(?=    pub unsafe fn freeze)/, `
    unsafe fn read_screen(desktop: Area) -> Result<Surface, String> {
        let mut source = Surface::new(desktop.width, desktop.height)?;
        let bytes = std::fs::read(std::path::Path::new(&std::env::var("VX_DEMO").unwrap()).join("page.bgra")).unwrap();
        bytemuck::cast_slice_mut(source.data_mut()).copy_from_slice(&bytes);
        Ok(source)
    }
    pub(super) fn write_demo(&mut self, scene: &Scene<'_>, file: &std::path::Path) {
        unsafe { self.render(scene).unwrap(); GdiFlush(); }
        let img = crop_image(self.back.data(), self.bounds.width as usize, self.bounds);
        std::fs::write(file, img.png().unwrap()).unwrap();
    }
`)
  patch('screen.rs', /use windows_sys[\s\S]*?\};/, '')
  patch('screen.rs', /    pub fn at[\s\S]*?(?=    pub fn px)/, `
    pub fn at(full: Area, _: Point) -> Self { Self { full, work: full, dpi: 96 } }
`)
  patch('scene.rs', /fn down\(key: u16\) -> bool \{[^]*?\n\}/, 'fn down(_: u16) -> bool { false }\n#[cfg(test)] mod workflow;')
  patch('delivery.rs', '    fn create(', '    pub(super) fn create(')
  fs.copyFileSync(path.join(__dirname,'workflow.rs'), path.join(base,'scene/workflow.rs'))
  fs.mkdirSync(path.join(work,'profile'), {recursive:true})
  const env = {...process.env, VX_DEMO:work, LOCALAPPDATA:path.join(work,'profile'),
    CARGO_TARGET_DIR:path.join(work,'target'), CARGO_PROFILE_DEV_DEBUG:'0'}
  execFileSync('cargo', ['test', '--offline', '--locked', '--manifest-path', path.join(source,'desktop/src-tauri/Cargo.toml'),
    '--', '--exact', 'overlay::scene::workflow::workflow_offscreen', '--nocapture'], {env, cwd:work, stdio:'inherit'})
}
