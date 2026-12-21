fn main() {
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
