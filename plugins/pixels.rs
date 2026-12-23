//! One flattened PNG in, one line of JSON out. No screen, filesystem or clipboard access.
use std::io::{self, Cursor, Read};

const MAX_BYTES: usize = 64 * 1024 * 1024;
const MAX_PIXELS: usize = 16 * 1024 * 1024;
const MAX_EDGE: usize = 16384;

pub struct Image {
    pub width: usize,
    pub height: usize,
    pub gray: Vec<u8>,
}

pub fn run<T: Into<serde_json::Value>>(recognize: fn(Image) -> Result<T, &'static str>) {
    let result = read_image(io::stdin().lock())
        .ok_or("failed")
        .and_then(recognize);
    let reply = match result.map(Into::into) {
        Ok(serde_json::Value::String(text)) => serde_json::json!({ "text": text }),
        Ok(reply) => reply,
        Err(error) => serde_json::json!({ "error": error }),
    };
    println!("{reply}");
}

fn read_image(source: impl Read) -> Option<Image> {
    let mut bytes = Vec::new();
    source
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > MAX_BYTES {
        return None;
    }
    let mut input = Cursor::new(&bytes);
    let mut decoder = png::Decoder::new(&mut input);
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let info = decoder.read_header_info().ok()?;
    let (width, height) = (info.width as usize, info.height as usize);
    if width.max(height) > MAX_EDGE || width * height > MAX_PIXELS {
        return None;
    }
    let mut reader = decoder.read_info().ok()?;
    if reader.info().animation_control.is_some() {
        return None;
    }
    let channels = reader.output_color_type().0.samples();
    let mut gray = vec![0; width * height];
    let mut line = Vec::with_capacity(width);
    let mut offset = 0;
    while let Some(row) = reader.next_interlaced_row().ok()? {
        line.clear();
        line.extend(row.data().chunks_exact(channels).map(luminance));
        match row.interlace() {
            png::InterlaceInfo::Null(_) => {
                gray[offset..offset + width].copy_from_slice(&line);
                offset += width;
            }
            png::InterlaceInfo::Adam7(pass) => {
                png::expand_interlaced_row(&mut gray, width, &line, pass, 8)
            }
        }
    }
    reader.finish().ok()?;
    (input.position() == bytes.len() as u64).then_some(Image {
        width,
        height,
        gray,
    })
}

fn luminance(pixel: &[u8]) -> u8 {
    let y = if pixel.len() < 3 {
        pixel[0] as u32
    } else {
        (77 * pixel[0] as u32 + 150 * pixel[1] as u32 + 29 * pixel[2] as u32) >> 8
    };
    // Composite against white, never recognize the RGB hidden by transparent pixels.
    let alpha = match pixel {
        [_, a] | [_, _, _, a] => *a as u32,
        _ => 255,
    };
    (255 - (255 - y) * alpha / 255) as u8
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transparent_rgb_is_invisible_and_only_one_png_is_accepted() {
        let mut bytes = vec![];
        let mut encoder = png::Encoder::new(&mut bytes, 3, 1);
        encoder.set_color(png::ColorType::Rgba);
        let mut writer = encoder.write_header().unwrap();
        writer
            .write_image_data(&[0, 0, 0, 0, 0, 0, 0, 255, 255, 255, 255, 255])
            .unwrap();
        writer.finish().unwrap();
        assert_eq!(read_image(&bytes[..]).unwrap().gray, [255, 0, 255]);
        assert!(read_image(&bytes[..bytes.len() - 1]).is_none());
        bytes.extend_from_within(..);
        assert!(read_image(&bytes[..]).is_none());
    }

    #[test]
    fn rejects_excessive_edges_and_pixel_counts() {
        for (width, height) in [(16385, 1), (1, 16385), (4097, 4096)] {
            let mut bytes = vec![];
            let encoder = png::Encoder::new(&mut bytes, width, height);
            let mut writer = encoder.write_header().unwrap();
            writer
                .write_image_data(&vec![0; (width * height) as usize])
                .unwrap();
            writer.finish().unwrap();
            assert!(read_image(&bytes[..]).is_none());
        }
    }
}
