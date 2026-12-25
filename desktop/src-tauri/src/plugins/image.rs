//! One request per verified plugin process. The scroll panel stays open until
//! the user chooses to finish or cancel. Recognition is non-interactive.
use super::{launch, pipe::exchange, Kind};
mod action;
use crate::output::Image;
pub(crate) use action::{process, Outcome, SelectedText, SelectionInput};
use serde::Deserialize;
use std::{io::Cursor, time::Duration};

const MAX_RECOGNITION_PNG: usize = 64 * 1024 * 1024;
const MAX_REPLY: usize = 1024 * 1024;
const MAX_SCROLL_PNG: usize = 80 * 1024 * 1024;
const MAX_SCROLL_PIXELS: usize = 24_000_000;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recognition {
    pub text: String,
    #[serde(default)]
    pub words: Vec<Word>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Word {
    pub text: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub line: u32,
}

pub(crate) fn recognize(
    kind: Kind,
    png: &[u8],
    cancel: Option<&std::sync::atomic::AtomicBool>,
) -> Result<Recognition, String> {
    if !matches!(kind, Kind::Ocr | Kind::Qr) || png.len() > MAX_RECOGNITION_PNG {
        return Err("failed".into());
    }
    let mut decoder = png::Decoder::new(Cursor::new(png));
    let header = decoder.read_header_info().map_err(|_| "failed")?;
    if header.width.max(header.height) > 16384 || header.width * header.height > 16 * 1024 * 1024 {
        return Err("failed".into());
    }
    let cmd = launch(kind).map_err(|_| "unavailable")?;
    let spatial = kind == Kind::Ocr && cmd.format >= 2;
    parse_reply(
        &exchange(
            cmd,
            Some(png),
            MAX_REPLY,
            Some(Duration::from_secs(30)),
            cancel,
            None,
        )?,
        spatial,
        header.width as i32,
        header.height as i32,
    )
}

// Only the supplied PNG is addressable. A selectable range must also be an
// exact substring of the reported text, including its original line breaks.
fn aligned(result: &Recognition, width: i32, height: i32) -> bool {
    let mut rest = result.text.as_str();
    let mut line = 0;
    for word in &result.words {
        if word.x < 0
            || word.y < 0
            || word.w <= 0
            || word.h <= 0
            || word.x > width - word.w
            || word.y > height - word.h
            || word.text.trim() != word.text
            || word.text.is_empty()
            || word.text.contains(['\n', '\r'])
        {
            return false;
        }
        let start = rest.trim_start();
        line += rest[..rest.len() - start.len()].matches('\n').count() as u32;
        let Some(tail) = start.strip_prefix(&word.text) else {
            return false;
        };
        if word.line != line {
            return false;
        }
        rest = tail;
    }
    rest.trim().is_empty()
}

fn parse_reply(
    bytes: &[u8],
    spatial: bool,
    width: i32,
    height: i32,
) -> Result<Recognition, String> {
    #[derive(Deserialize)]
    #[serde(untagged, deny_unknown_fields)]
    enum Reply {
        Content(Recognition),
        Failure { error: String },
    }
    let line = bytes.strip_suffix(b"\n").unwrap_or(bytes);
    if line.contains(&b'\n') {
        return Err("failed".into());
    }
    match serde_json::from_slice(line) {
        Ok(Reply::Content(result))
            if !result.text.contains('\0')
                && (if spatial {
                    aligned(&result, width, height)
                } else {
                    result.words.is_empty()
                }) =>
        {
            Ok(result)
        }
        Ok(Reply::Failure { error }) if error == "unavailable" => Err(error),
        _ => Err("failed".into()),
    }
}

pub(crate) fn scroll(area: [i32; 4], lang: &str) -> Result<Option<Image>, String> {
    let [x, y, width, height] = area;
    if !(64..=8192).contains(&width)
        || !(80..=8192).contains(&height)
        || (width * height) as usize > MAX_SCROLL_PIXELS
        || x.checked_add(width).is_none()
        || y.checked_add(height).is_none()
    {
        return Err("failed".into());
    }
    if !super::available(Kind::Scroll) {
        return super::scroll::capture(area, lang);
    }
    let mut cmd = launch(Kind::Scroll).map_err(|_| "unavailable")?;
    cmd.args(area.map(|v| v.to_string())).arg(lang);
    let bytes = exchange(cmd, None, MAX_SCROLL_PNG, None, None, None)?;
    if bytes.is_empty() {
        return Ok(None);
    }
    decode_scroll(&bytes, width, height)
        .map(Some)
        .ok_or_else(|| "failed".into())
}

/// The caller supplies only flattened PNGs chosen in the history UI. Strip
/// ancillary metadata on both input and output; paths never cross the pipe.
pub(crate) fn combine(images: &[Vec<u8>], overrides: super::Overrides) -> Result<Vec<u8>, String> {
    if !(2..=16).contains(&images.len()) {
        return Err("failed".into());
    }
    let mut payload = Vec::new();
    let mut pixels = 0;
    let mut size = 0;
    for image in images {
        size += image.len();
        if size > MAX_RECOGNITION_PNG {
            return Err("tooLarge".into());
        }
        let frame = flat_image(image).ok_or("failed")?;
        pixels += frame.pixels.len();
        if pixels > MAX_SCROLL_PIXELS {
            return Err("tooLarge".into());
        }
        let png = frame.png().map_err(|_| "failed")?;
        if payload.len() + png.len() + 4 > MAX_RECOGNITION_PNG {
            return Err("tooLarge".into());
        }
        payload.extend_from_slice(&(png.len() as u32).to_le_bytes());
        payload.extend_from_slice(&png);
    }
    let cmd = super::launch_with(Kind::Stitch, overrides).map_err(|_| "unavailable")?;
    let reply = exchange(
        cmd,
        Some(&payload),
        MAX_SCROLL_PNG,
        Some(Duration::from_secs(60)),
        None,
        None,
    )?;
    flat_image(&reply)
        .ok_or("failed")?
        .png()
        .map_err(|_| "failed".into())
}

fn flat_image(bytes: &[u8]) -> Option<Image> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    let head = decoder.read_header_info().ok()?;
    if head.width == 0 || head.width > 32768 {
        return None;
    }
    decode_scroll(bytes, head.width as i32, 1)
}

fn decode_scroll(bytes: &[u8], width: i32, min_height: i32) -> Option<Image> {
    let mut cursor = Cursor::new(bytes);
    let mut decoder = png::Decoder::new(&mut cursor);
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    let info = decoder.read_header_info().ok()?;
    if info.width != width as u32
        || !(min_height as u32..=32768).contains(&info.height)
        || info.width as usize * info.height as usize > MAX_SCROLL_PIXELS
        || info.interlaced
        || info.bit_depth != png::BitDepth::Eight
        || !matches!(info.color_type, png::ColorType::Rgb | png::ColorType::Rgba)
    {
        return None;
    }
    let height = info.height as i32;
    let channels = info.color_type.samples();
    let mut reader = decoder.read_info().ok()?;
    if reader.info().animation_control.is_some() || reader.info().trns.is_some() {
        return None;
    }
    let count = (width * height) as usize;
    let mut pixels = Vec::with_capacity(count);
    while let Some(row) = reader.next_row().ok()? {
        for pixel in row.data().chunks_exact(channels) {
            if channels == 4 && pixel[3] != 255 {
                return None;
            }
            pixels.push(u32::from_be_bytes([255, pixel[0], pixel[1], pixel[2]]));
        }
    }
    reader.finish().ok()?;
    (pixels.len() == count && cursor.position() == bytes.len() as u64).then_some(Image {
        width,
        height,
        pixels,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognition_preserves_only_text_and_known_errors() {
        let parse_reply = |bytes: &[u8]| super::parse_reply(bytes, false, 10, 10).map(|r| r.text);
        assert_eq!(
            parse_reply(b"{\"text\":\"line 1\\nline 2\"}\n").unwrap(),
            "line 1\nline 2"
        );
        assert_eq!(parse_reply(br#"{"text":""}"#).unwrap(), "");
        assert_eq!(
            parse_reply(br#"{"error":"unavailable"}"#).unwrap_err(),
            "unavailable"
        );
        for bad in [
            &b""[..],
            br#"{"error":"C:/private.png"}"#,
            br#"{"text":"copy","error":"failed"}"#,
            br#"{"text":"one"}{"text":"two"}"#,
            b"{\"text\":\"ok\"}\n\n",
            b"{\n\"text\":\"ok\"}",
        ] {
            assert_eq!(parse_reply(bad).unwrap_err(), "failed");
        }
    }

    #[test]
    fn word_boxes_require_reproducible_text_and_bounded_coordinates() {
        let mut msg = serde_json::json!({"text":"在 A","words":[
            {"x":0,"y":0,"w":4,"h":10,"line":0,"text":"在"},
            {"x":6,"y":0,"w":4,"h":10,"line":0,"text":"A"}
        ]});
        let valid =
            |m: &serde_json::Value| parse_reply(m.to_string().as_bytes(), true, 10, 10).is_ok();
        assert!(valid(&msg));
        for (k, v) in [("x", -1), ("y", 1), ("w", 5), ("h", i32::MAX), ("line", 1)] {
            let mut bad = msg.clone();
            bad["words"][1][k] = v.into();
            assert!(!valid(&bad));
        }
        msg["text"] = "在 B".into();
        assert!(!valid(&msg));
    }

    fn png(width: u32, height: u32, rgb: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, width, height);
        encoder.set_color(png::ColorType::Rgb);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(rgb).unwrap();
        writer.finish().unwrap();
        bytes
    }

    #[test]
    fn scroll_is_top_down_opaque_and_preserves_the_selected_width() {
        let mut bytes = png(1, 2, &[1, 2, 3, 4, 5, 6]);
        let image = decode_scroll(&bytes, 1, 1).unwrap();
        assert_eq!((image.width, image.height), (1, 2));
        assert_eq!(image.pixels, [0xff010203, 0xff040506]);
        assert!(decode_scroll(&bytes, 2, 1).is_none());
        assert!(decode_scroll(&bytes, 1, 3).is_none());
        assert!(decode_scroll(&bytes[..bytes.len() - 1], 1, 1).is_none());
        bytes.extend_from_within(..);
        assert!(decode_scroll(&bytes, 1, 1).is_none());
    }

    #[test]
    fn height_limit_is_inclusive_and_separate_from_the_pixel_limit() {
        for height in [32768, 32769] {
            let bytes = png(1, height, &vec![0; height as usize * 3]);
            assert_eq!(decode_scroll(&bytes, 1, 1).is_some(), height == 32768);
        }
    }

    #[test]
    fn invalid_requests_never_launch_a_plugin() {
        let bytes = png(1, 1, &[0, 0, 0]);
        for kind in [Kind::Scroll, Kind::Handwriting, Kind::PinPlus] {
            assert_eq!(recognize(kind, &bytes, None).unwrap_err(), "failed");
        }
        assert_eq!(recognize(Kind::Ocr, b"bad", None).unwrap_err(), "failed");
        assert!(scroll([i32::MAX, 0, 400, 120], "zh").is_err());
        assert!(scroll([0, 0, 8192, 8192], "zh").is_err());
        assert!(scroll([0, 0, 400, -1], "zh").is_err());
    }
}
