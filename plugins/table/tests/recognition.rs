use serde_json::{json, Value};
use std::io::Write;
use std::process::{Command, Stdio};

fn run(input: &[u8], lang: &str) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_voxnip-table"))
        .env(
            "VOXNIP_PLUGIN_SETTINGS",
            json!({"language":lang}).to_string(),
        )
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(result.status.success());
    assert_eq!(result.stdout.iter().filter(|&&b| b == b'\n').count(), 1);
    serde_json::from_slice(&result.stdout).unwrap()
}

fn table(filled: bool) -> Vec<u8> {
    let (width, height) = (641, 217);
    let mut pixels = vec![255; width * height];
    for (i, v) in pixels.iter_mut().enumerate() {
        if i % width % 160 == 0 || i / width % 72 == 0 {
            *v = 60;
        }
    }
    if filled {
        let h = [17, 17, 17, 31, 17, 17, 17];
        let e = [31, 16, 16, 30, 16, 16, 31];
        let l = [16, 16, 16, 16, 16, 16, 31];
        let o = [14, 17, 17, 17, 17, 17, 14];
        for (row, col) in [(0, 1), (0, 2), (2, 1), (2, 2)] {
            for (i, glyph) in [h, e, l, l, o].iter().enumerate() {
                for y in 0..28 {
                    for x in 0..20 {
                        if glyph[y / 4] & (16 >> (x / 4)) != 0 {
                            pixels[(22 + row * 72 + y) * width + 22 + col * 160 + i * 24 + x] = 0;
                        }
                    }
                }
            }
        }
    }
    let mut bytes = vec![];
    let encoder = png::Encoder::new(&mut bytes, width as u32, height as u32);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&pixels).unwrap();
    writer.finish().unwrap();
    bytes
}

#[test]
fn damaged_or_unsupported_input_has_no_partial_table() {
    assert_eq!(run(b"invalid", "en"), json!({"error":"failed"}));
    assert_eq!(run(&table(true), "unknown"), json!({"error":"unavailable"}));
}

#[test]
fn windows_reader_keeps_outer_columns_and_blank_row() {
    let blank = run(&table(false), "en");
    if blank == json!({"error":"unavailable"}) {
        eprintln!("Windows English OCR is not installed");
        return;
    }
    assert_eq!(blank, json!({"type":"text","text":""}));
    let data = run(&table(true), "en");
    assert_eq!(data["type"], "text");
    let text = data["text"].as_str().unwrap();
    let rows: Vec<_> = text
        .split("\r\n")
        .map(|s| s.split('\t').collect::<Vec<_>>())
        .collect();
    assert_eq!(rows.len(), 3, "{text:?}");
    assert_eq!(rows[1], ["", "", "", ""]);
    for i in [0, 2] {
        assert_eq!(rows[i].len(), 4);
        assert!(rows[i][0].is_empty() && rows[i][3].is_empty());
        assert!(!rows[i][1].is_empty() && !rows[i][2].is_empty(), "{text:?}");
    }
}
