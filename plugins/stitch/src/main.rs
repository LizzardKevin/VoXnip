//! Input is a sequence of little-endian u32 lengths and flattened PNGs.
//! Never read file names or open the user's screenshot directory.
use std::io::{self, Cursor, Read, Write};

const MAX_BYTES: usize = 64 * 1024 * 1024;
const MAX_AREA: usize = 24_000_000;
const MAX_EDGE: usize = 32768;
struct Image {
    w: usize,
    h: usize,
    rgb: Vec<u8>,
}

fn decode(bytes: &[u8], remaining: &mut usize) -> Option<Image> {
    let mut input = Cursor::new(bytes);
    let mut decoder = png::Decoder::new(&mut input);
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    let head = decoder.read_header_info().ok()?;
    let (w, h) = (head.width as usize, head.height as usize);
    if w.max(h) > MAX_EDGE
        || w * h > *remaining
        || head.interlaced
        || head.bit_depth != png::BitDepth::Eight
        || !matches!(head.color_type, png::ColorType::Rgb | png::ColorType::Rgba)
    {
        return None;
    }
    *remaining -= w * h;
    let channels = head.color_type.samples();
    let mut reader = decoder.read_info().ok()?;
    if reader.info().trns.is_some() || reader.info().animation_control.is_some() {
        return None;
    }
    let mut rgb = Vec::with_capacity(w * h * 3);
    while let Some(row) = reader.next_row().ok()? {
        if channels == 3 {
            rgb.extend_from_slice(row.data());
        } else {
            for pixel in row.data().as_chunks::<4>().0 {
                if pixel[3] != 255 {
                    return None;
                }
                rgb.extend_from_slice(&pixel[..3]);
            }
        }
    }
    reader.finish().ok()?;
    (rgb.len() == w * h * 3 && input.position() == bytes.len() as u64).then_some(Image {
        w,
        h,
        rgb,
    })
}

fn read_images(mut input: &[u8]) -> Option<Vec<Image>> {
    let mut images = Vec::new();
    let mut remaining = MAX_AREA;
    while !input.is_empty() {
        if images.len() >= 16 {
            return None;
        }
        let (prefix, rest) = input.split_at_checked(4)?;
        let n = u32::from_le_bytes(prefix.try_into().ok()?) as usize;
        let (bytes, tail) = rest.split_at_checked(n)?;
        images.push(decode(bytes, &mut remaining)?);
        input = tail;
    }
    (images.len() >= 2).then_some(images)
}

fn combine(images: &[Image], settings: &serde_json::Value) -> Option<Image> {
    let n = images.len();
    let cols = match settings["layout"].as_str().unwrap_or("vertical") {
        "vertical" => 1,
        "horizontal" => n,
        "grid" => (1..=n).find(|x| x * x >= n)?,
        _ => return None,
    };
    let gap = settings["gap"]
        .as_str()
        .unwrap_or("8")
        .parse::<usize>()
        .ok()?;
    if gap > 32 {
        return None;
    }
    let bg = match settings["background"].as_str().unwrap_or("white") {
        "black" => 0,
        "gray" => 230,
        "white" => 255,
        _ => return None,
    };
    let rows = n.div_ceil(cols);
    let mut widths = vec![0; cols];
    let mut heights = vec![0; rows];
    for (i, image) in images.iter().enumerate() {
        widths[i % cols] = widths[i % cols].max(image.w);
        heights[i / cols] = heights[i / cols].max(image.h);
    }
    let w = widths.iter().sum::<usize>() + (cols - 1) * gap;
    let h = heights.iter().sum::<usize>() + (rows - 1) * gap;
    if w.max(h) > MAX_EDGE || w * h > MAX_AREA {
        return None;
    }
    let mut rgb = vec![bg; w * h * 3];
    for (i, image) in images.iter().enumerate() {
        let (col, row) = (i % cols, i / cols);
        let x = widths[..col].iter().sum::<usize>() + col * gap + (widths[col] - image.w) / 2;
        let y = heights[..row].iter().sum::<usize>() + row * gap + (heights[row] - image.h) / 2;
        for (j, src) in image.rgb.chunks_exact(image.w * 3).enumerate() {
            let start = ((y + j) * w + x) * 3;
            rgb[start..start + src.len()].copy_from_slice(src);
        }
    }
    Some(Image { w, h, rgb })
}

fn encode(image: &Image, output: impl Write) -> Option<()> {
    let mut encoder = png::Encoder::new(output, image.w as u32, image.h as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header().ok()?;
    writer.write_image_data(&image.rgb).ok()?;
    writer.finish().ok()
}

fn run() -> Option<()> {
    let mut input = Vec::new();
    io::stdin()
        .lock()
        .take((MAX_BYTES + 65) as u64)
        .read_to_end(&mut input)
        .ok()?;
    if input.len() > MAX_BYTES + 64 {
        return None;
    }
    let images = read_images(&input)?;
    drop(input);
    let settings = std::env::var("VOXNIP_PLUGIN_SETTINGS")
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let out = combine(&images, &settings)?;
    drop(images);
    encode(&out, io::stdout().lock())
}

fn main() -> std::process::ExitCode {
    if run().is_some() {
        std::process::ExitCode::SUCCESS
    } else {
        std::process::ExitCode::FAILURE
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn img(w: usize, h: usize, gray: u8) -> Image {
        Image {
            w,
            h,
            rgb: vec![gray; w * h * 3],
        }
    }
    #[test]
    fn layouts_preserve_order_and_fill_padding() {
        let images = [img(1, 1, 1), img(1, 1, 2), img(1, 1, 3)];
        for (layout, size, pixels) in [
            ("vertical", (1, 5), vec![1, 0, 2, 0, 3]),
            ("horizontal", (5, 1), vec![1, 0, 2, 0, 3]),
            ("grid", (3, 3), vec![1, 0, 2, 0, 0, 0, 3, 0, 0]),
        ] {
            let out = combine(
                &images,
                &json!({"layout":layout,"gap":"1","background":"black"}),
            )
            .unwrap();
            assert_eq!((out.w, out.h), size);
            assert_eq!(out.rgb.into_iter().step_by(3).collect::<Vec<_>>(), pixels);
        }
    }
    #[test]
    fn reject_large_empty_and_truncated_payloads() {
        assert!(combine(&[img(1, 8192, 0), img(8192, 1, 0)], &json!({})).is_none());
        let mut bytes = Vec::new();
        encode(&img(2, 1, 50), &mut bytes).unwrap();
        let mut data = (bytes.len() as u32).to_le_bytes().to_vec();
        data.extend(bytes);
        assert!(read_images(&data).is_none());
        data.extend_from_within(..);
        assert_eq!(read_images(&data).unwrap()[1].rgb, [50; 6]);
        data.pop();
        assert!(read_images(&data).is_none());
        assert!(read_images(&u32::MAX.to_le_bytes()).is_none());
    }
}
