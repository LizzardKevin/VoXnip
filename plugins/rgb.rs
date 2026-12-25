//! Common decoder for already flattened, opaque 8-bit screenshot pixels.
use std::io::Cursor;

pub const MAX_BYTES: usize = 64 * 1024 * 1024;
pub struct Image {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<[u8; 3]>,
}

pub fn decode(bytes: &[u8], max_edge: usize, max_area: usize) -> Option<Image> {
    if bytes.len() > MAX_BYTES {
        return None;
    }
    let mut input = Cursor::new(bytes);
    let mut decoder = png::Decoder::new(&mut input);
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    let head = decoder.read_header_info().ok()?;
    let (width, height) = (head.width as usize, head.height as usize);
    if width.max(height) > max_edge
        || width * height > max_area
        || head.interlaced
        || head.bit_depth != png::BitDepth::Eight
        || !matches!(head.color_type, png::ColorType::Rgb | png::ColorType::Rgba)
    {
        return None;
    }
    let channels = head.color_type.samples();
    let mut reader = decoder.read_info().ok()?;
    if reader.info().trns.is_some() || reader.info().animation_control.is_some() {
        return None;
    }
    let mut pixels = Vec::with_capacity(width * height);
    while let Some(row) = reader.next_row().ok()? {
        if channels == 3 {
            pixels.extend_from_slice(row.data().as_chunks::<3>().0);
        } else {
            for &[r, g, b, a] in row.data().as_chunks::<4>().0 {
                if a != 255 {
                    return None;
                }
                pixels.push([r, g, b]);
            }
        }
    }
    reader.finish().ok()?;
    (pixels.len() == width * height && input.position() == bytes.len() as u64).then_some(Image {
        width,
        height,
        pixels,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_hidden_pixels_partial_records_excessive_edges_and_area() {
        let png = |alpha| {
            let mut bytes = vec![];
            let mut encoder = png::Encoder::new(&mut bytes, 3, 2);
            encoder.set_color(png::ColorType::Rgba);
            let mut writer = encoder.write_header().unwrap();
            writer
                .write_image_data(&[1, 2, 3, alpha].repeat(6))
                .unwrap();
            writer.finish().unwrap();
            bytes
        };
        let valid = png(255);
        assert_eq!(decode(&valid, 3, 6).unwrap().pixels, [[1, 2, 3]; 6]);
        assert!(decode(&valid, 2, 6).is_none());
        assert!(decode(&valid, 3, 5).is_none());
        assert!(decode(&valid[..valid.len() - 1], 3, 6).is_none());
        assert!(decode(&[valid.clone(), valid].concat(), 3, 6).is_none());
        assert!(decode(&png(254), 3, 6).is_none());
        assert!(decode(&png(0), 3, 6).is_none());
    }
}
