//! Compile with rustc --edition=2021 -O main.rs -o dimensions.exe.
use std::io::{self, Read};

fn dimensions(mut input: impl Read) -> Option<(u32, u32)> {
    let mut header = [0; 24];
    input.read_exact(&mut header).ok()?;
    if &header[..16] != b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR" {
        return None;
    }
    let width = u32::from_be_bytes(header[16..20].try_into().ok()?);
    let height = u32::from_be_bytes(header[20..24].try_into().ok()?);
    if width == 0 || height == 0 || width.max(height) > 16384 || width * height > 16 * 1024 * 1024 {
        return None;
    }
    // Consume the full bounded input before replying, even for large PNGs.
    const LIMIT: u64 = 64 * 1024 * 1024 - 24;
    (io::copy(&mut input.take(LIMIT + 1), &mut io::sink()).ok()? <= LIMIT)
        .then_some((width, height))
}

fn main() {
    match dimensions(io::stdin().lock()) {
        Some((w, h)) => println!(r#"{{"type":"text","text":"{w} × {h} px"}}"#),
        None => println!(r#"{{"error":"failed"}}"#),
    }
}

#[test]
fn dimensions_are_physical_pixels() {
    let png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR\x00\x00\x01\x40\x00\x00\x00\xf0";
    assert_eq!(dimensions(&png[..]), Some((320, 240)));
    assert_eq!(dimensions(&png[..19]), None);
}
