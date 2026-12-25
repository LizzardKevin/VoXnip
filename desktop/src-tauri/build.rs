fn official_catalog() {
    let index = "../official-plugins.json";
    println!("cargo:rerun-if-changed={index}");
    let entries: std::collections::BTreeMap<String, String> =
        serde_json::from_slice(&std::fs::read(index).unwrap()).unwrap();
    let mut rows = Vec::new();
    for (id, stem) in entries {
        let path = format!("../../plugins/{id}/plugin.json");
        println!("cargo:rerun-if-changed={path}");
        let spec: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(spec["id"], format!("org.voxnip.{id}"));
        let version = spec["version"].as_str().unwrap();
        assert!(
            version.split('.').count() == 3 && version.split('.').all(|s| s.parse::<u32>().is_ok())
        );
        assert!(stem.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-'));
        rows.push((
            id,
            version.to_owned(),
            format!("VoXnip-{stem}-{version}-windows-x64.vxplugin"),
        ));
    }
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    std::fs::write(
        out.join("catalog.rs"),
        format!(
            "const CATALOG: [(&str,&str,&str);{}] = {rows:?};",
            rows.len()
        ),
    )
    .unwrap();
}

fn main() {
    official_catalog();
    compile_glass();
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

fn compile_glass() {
    use windows::{
        core::PCSTR,
        Win32::Graphics::Direct3D::Fxc::{
            D3DCompile, D3DStripShader, D3DCOMPILER_STRIP_DEBUG_INFO,
            D3DCOMPILER_STRIP_REFLECTION_DATA, D3DCOMPILE_OPTIMIZATION_LEVEL3,
        },
    };
    let file = "src/overlay/graphics/glass.hlsl";
    println!("cargo:rerun-if-changed={file}");
    let source = std::fs::read(file).unwrap();
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    for entry in ["horizontal", "vertical", "refract"] {
        let name = std::ffi::CString::new(entry).unwrap();
        let (mut code, mut diagnostic) = (None, None);
        unsafe {
            let result = D3DCompile(
                source.as_ptr().cast(),
                source.len(),
                PCSTR::null(),
                None,
                None,
                PCSTR(name.as_ptr().cast()),
                windows::core::s!("cs_5_0"),
                D3DCOMPILE_OPTIMIZATION_LEVEL3,
                0,
                &mut code,
                Some(&mut diagnostic),
            );
            if let Some(message) = diagnostic {
                let text = std::slice::from_raw_parts(
                    message.GetBufferPointer().cast(),
                    message.GetBufferSize(),
                );
                println!("cargo:warning={}", String::from_utf8_lossy(text));
            }
            result.expect("无法编译玻璃着色器");
            let code = code.unwrap();
            // Binding slots are explicit; runtime shader reflection is unused.
            let code = D3DStripShader(
                code.GetBufferPointer(),
                code.GetBufferSize(),
                (D3DCOMPILER_STRIP_REFLECTION_DATA.0 | D3DCOMPILER_STRIP_DEBUG_INFO.0) as u32,
            )
            .expect("无法精简玻璃着色器");
            std::fs::write(
                out.join(format!("{entry}.cso")),
                std::slice::from_raw_parts::<u8>(
                    code.GetBufferPointer().cast(),
                    code.GetBufferSize(),
                ),
            )
            .unwrap();
        }
    }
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
