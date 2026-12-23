use serde_json::{json, Value};
use std::{
    io::Write,
    process::{Command, Stdio},
};

fn run(bytes: &[u8], language: &str) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_voxnip-recognition"))
        .arg("ocr")
        .env(
            "VOXNIP_PLUGIN_SETTINGS",
            json!({"language":language}).to_string(),
        )
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(bytes).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    assert_eq!(output.stdout.iter().filter(|&&b| b == b'\n').count(), 1);
    serde_json::from_slice(&output.stdout).unwrap()
}

fn png(width: u32, height: u32, pixels: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    let encoder = png::Encoder::new(&mut bytes, width, height);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(pixels).unwrap();
    writer.finish().unwrap();
    bytes
}

#[test]
fn invalid_input_and_missing_language_do_not_produce_text() {
    assert_eq!(run(b"invalid", "auto"), json!({"error":"failed"}));
    let blank = png(2, 1, &[255, 255]);
    assert_eq!(run(&blank, "unknown"), json!({"error":"unavailable"}));
}

#[test]
fn reports_empty_images_and_original_pixel_positions_with_windows_english() {
    let blank = run(&png(2, 1, &[255, 255]), "en");
    if blank == json!({"error":"unavailable"}) {
        eprintln!("Windows English OCR is not installed");
        return;
    }
    assert_eq!(blank, json!({"text":"", "words":[]}));

    // Render HELLO in a small bitmap font far from the origin. Cropping and
    // magnification both need to be reversed for a hit on the source label.
    let h = [17, 17, 17, 31, 17, 17, 17];
    let e = [31, 16, 16, 30, 16, 16, 31];
    let l = [16, 16, 16, 16, 16, 16, 31];
    let o = [14, 17, 17, 17, 17, 17, 14];
    let mut pixels = vec![255; 1920 * 800];
    for (i, glyph) in [h, e, l, l, o].iter().enumerate() {
        for y in 0..28 {
            for x in 0..20 {
                if glyph[y / 4] & (16 >> (x / 4)) != 0 {
                    pixels[(567 + y) * 1920 + 1234 + i * 24 + x] = 0;
                }
            }
        }
    }
    let reply = run(&png(1920, 800, &pixels), "en");
    let words = reply["words"].as_array().unwrap();
    assert_eq!(words.len(), 1, "{reply}");
    assert_eq!(words[0]["text"], reply["text"]);
    assert_eq!(words[0]["line"], 0);
    for (key, expected) in [("x", 1234), ("y", 567), ("w", 116), ("h", 28)] {
        assert!(
            words[0][key].as_u64().unwrap().abs_diff(expected) < 10,
            "{reply}"
        );
    }
}
