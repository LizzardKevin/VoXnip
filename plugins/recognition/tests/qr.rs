use qrcode::QrCode;
use std::{
    io::Write,
    process::{Command, Stdio},
};

fn run(input: &[u8]) -> serde_json::Value {
    run_with(input, None)
}

fn run_with(input: &[u8], settings: Option<&str>) -> serde_json::Value {
    let mut command = Command::new(env!("CARGO_BIN_EXE_voxnip-recognition"));
    command.arg("qr").env_remove("VOXNIP_PLUGIN_SETTINGS");
    if let Some(settings) = settings {
        command.env("VOXNIP_PLUGIN_SETTINGS", settings);
    }
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    assert_eq!(output.stdout.iter().filter(|&&b| b == b'\n').count(), 1);
    serde_json::from_slice(&output.stdout).unwrap()
}

fn png(width: usize, height: usize, data: &[u8]) -> Vec<u8> {
    let mut bytes = vec![];
    let mut encoder = png::Encoder::new(&mut bytes, width as u32, height as u32);
    encoder.set_color(png::ColorType::Rgb);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(data).unwrap();
    writer.finish().unwrap();
    bytes
}

fn raster(text: &str, side: usize, dark: [u8; 3], light: [u8; 3]) -> Vec<u8> {
    let code = QrCode::new(text).unwrap();
    let module = |n: usize| n * code.width() / side;
    let mut data = Vec::with_capacity(side * side * 3);
    for y in 0..side {
        for x in 0..side {
            data.extend(if code[(module(x), module(y))] == qrcode::Color::Dark {
                dark
            } else {
                light
            });
        }
    }
    data
}

#[test]
fn selections_can_touch_all_four_edges_in_either_polarity() {
    let text = "https://example.org/share/sample-2026?id=12345";
    for side in [210, 97, 80, QrCode::new(text).unwrap().width() + 1] {
        for ink in [0, 255] {
            let data = raster(text, side, [ink; 3], [!ink; 3]);
            assert_eq!(run(&png(side, side, &data))["text"], text, "{side}/{ink}");
        }
    }
}

#[test]
fn a_single_pixel_per_module_retains_utf8_text() {
    let text = "截语 · 测试";
    let side = QrCode::new(text).unwrap().width();
    let data = raster(text, side, [0; 3], [255; 3]);
    assert_eq!(run(&png(side, side, &data))["text"], text);
}

#[test]
fn fractional_zoom_with_asymmetric_margins() {
    let text = "扫码";
    let side = QrCode::new(text).unwrap().width() + 1;
    let code = raster(text, side, [255; 3], [0; 3]);
    let mut data = vec![0; (side + 7) * (side + 4) * 3];
    for (y, row) in code.chunks_exact(side * 3).enumerate() {
        let start = ((y + 1) * (side + 7) + 5) * 3;
        data[start..start + row.len()].copy_from_slice(row);
    }
    assert_eq!(run(&png(side + 7, side + 4, &data))["text"], text);
}

#[test]
fn colored_code_on_a_dark_page_uses_the_contrast_inside_the_code() {
    let text = "https://example.org/pay";
    let paper = [220, 240, 255];
    let code = raster(text, 200, [115, 180, 225], paper);
    let mut page = vec![12; 512 * 512 * 3];
    let margin = paper.repeat(240);
    for (y, row) in page.as_chunks_mut::<{ 512 * 3 }>().0.iter_mut().enumerate() {
        if (80..320).contains(&y) {
            row[80 * 3..320 * 3].copy_from_slice(&margin);
        }
        if (100..300).contains(&y) {
            row[100 * 3..300 * 3].copy_from_slice(&code.as_chunks::<600>().0[y - 100]);
        }
    }
    assert_eq!(run(&png(512, 512, &page))["text"], text);
}

#[test]
fn identical_physical_codes_are_each_returned_once() {
    let code = raster("again", 84, [0; 3], [255; 3]);
    let mut data = Vec::new();
    for row in code.as_chunks::<{ 84 * 3 }>().0 {
        data.extend_from_slice(row);
        data.extend([255; 12 * 3]);
        data.extend_from_slice(row);
    }
    assert_eq!(run(&png(180, 84, &data))["text"], "again\nagain");
}

#[test]
fn codes_are_in_reading_order_across_polarities_and_rotations() {
    const SIZE: usize = 256;
    let samples = ["截语", "https://example.org/?q=\"x\"", "a\nb", "123456"];
    let mut data = Vec::new();
    for (turns, sample) in samples.iter().enumerate() {
        let code = QrCode::new(sample).unwrap();
        let modules = code.width();
        let scale = SIZE / (modules + 8);
        let offset = (SIZE - modules * scale) / 2;
        for row in 0..SIZE {
            for col in 0..SIZE {
                let (mut x, mut y) = (col, row);
                for _ in 0..turns {
                    (x, y) = (y, SIZE - 1 - x);
                }
                let inside = offset..offset + modules * scale;
                let dark = inside.contains(&x)
                    && inside.contains(&y)
                    && code[((x - offset) / scale, (y - offset) / scale)] == qrcode::Color::Dark;
                // Find the top code in the inverted pass, after the second one.
                data.extend([if dark ^ (turns % 2 == 0) { 0 } else { 255 }; 3]);
            }
        }
    }
    let input = png(SIZE, SIZE * samples.len(), &data);
    for settings in [None, Some(r#"{"firstOnly":false}"#)] {
        assert_eq!(
            run_with(&input, settings),
            serde_json::json!({"text":samples.join("\n")})
        );
    }
    assert_eq!(
        run_with(&input, Some(r#"{"firstOnly":true}"#)),
        serde_json::json!({"text":samples[0]})
    );
}

#[test]
fn invalid_input_is_distinct_from_a_valid_empty_image() {
    let image = png(3, 1, &[128; 9]);
    assert_eq!(run(&image), serde_json::json!({"text":""}));
    for input in [&b""[..], b"invalid", &image[..image.len() - 1]] {
        assert_eq!(run(input), serde_json::json!({"error":"failed"}));
    }
}
