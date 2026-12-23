fn main() {
    toolbar_glyphs();
    let css = "../../prototype/settings.css";
    println!("cargo:rerun-if-changed={css}");
    let source = std::fs::read_to_string(css).unwrap();
    let radius: u32 = source
        .split_once("--window-radius:")
        .unwrap()
        .1
        .split_once("px")
        .unwrap()
        .0
        .trim()
        .parse()
        .unwrap();
    println!("cargo:rustc-env=SETTINGS_RADIUS={radius}");
    println!("cargo:rerun-if-changed=../dist");
    tauri_build::build()
}

fn toolbar_glyphs() {
    use std::{fs, path::PathBuf};
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    let names = fs::read_to_string("../dist/tools.txt").expect("请先构建桌面界面");
    let ids: Vec<_> = names.lines().collect();
    assert!(ids
        .iter()
        .all(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric())));
    let variants = ids.join(", ");
    fs::write(
        out.join("icons.rs"),
        format!("#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum Icon {{ {variants} }}\n"),
    )
    .unwrap();
    let svg = fs::read("../dist/tools.svg").unwrap();
    let tree = resvg::usvg::Tree::from_data(&svg, &resvg::usvg::Options::default()).unwrap();
    let mut strip = resvg::tiny_skia::Pixmap::new(ids.len() as u32 * 72, 72).unwrap();
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(3., 3.),
        &mut strip.as_mut(),
    );
    let mut masks = Vec::new();
    for i in 0..ids.len() {
        for y in 0..72 {
            for x in 0..72 {
                let pixel = strip.pixel(i as u32 * 72 + x, y).unwrap();
                masks.extend_from_slice(&[pixel.red(), pixel.green()]);
            }
        }
    }
    use std::io::Write;
    let mut compressed =
        flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
    compressed.write_all(&masks).unwrap();
    fs::write(out.join("icons.deflate"), compressed.finish().unwrap()).unwrap();
}
