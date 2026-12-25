//! Input is a sequence of little-endian u32 lengths and flattened PNGs.
//! Never read file names or open the user's screenshot directory.
use std::io::{self, Cursor, Read, Write};

mod scale;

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
    let mut bytes_left = MAX_BYTES;
    while !input.is_empty() {
        if images.len() >= 16 {
            return None;
        }
        let (prefix, rest) = input.split_at_checked(4)?;
        let n = u32::from_le_bytes(prefix.try_into().ok()?) as usize;
        bytes_left = bytes_left.checked_sub(n)?;
        let (bytes, tail) = rest.split_at_checked(n)?;
        images.push(decode(bytes, &mut remaining)?);
        input = tail;
    }
    (images.len() >= 2).then_some(images)
}

fn combine(images: &[Image], settings: &serde_json::Value) -> Option<Image> {
    let n = images.len();
    if !(2..=16).contains(&n) {
        return None;
    }
    let options = settings.as_object()?;
    let choice = |key: &str, default| match options.get(key) {
        Some(value) => value.as_str(),
        None => Some(default),
    };
    let uniform = match choice("fit", "original")? {
        "original" => false,
        "uniform" => true,
        _ => return None,
    };
    let columns = match choice("columns", "auto")? {
        "auto" => (1..=n).find(|x| x * x >= n)?,
        value @ ("2" | "3" | "4") => value.parse::<usize>().ok()?.min(n),
        _ => return None,
    };
    let layout = choice("layout", "vertical")?;
    let cols = match layout {
        "vertical" => 1,
        "horizontal" => n,
        "grid" => columns,
        _ => return None,
    };
    let gap = choice("gap", "8")?.parse::<usize>().ok()?;
    if gap > 32 {
        return None;
    }
    let bg = match choice("background", "white")? {
        "black" => 0,
        "gray" => 230,
        "white" => 255,
        _ => return None,
    };
    let rows = n.div_ceil(cols);
    let min_w = images.iter().map(|image| image.w).min()?;
    let min_h = images.iter().map(|image| image.h).min()?;
    let fixed_cells = uniform && layout == "grid";
    let mut widths = vec![if fixed_cells { min_w } else { 0 }; cols];
    let mut heights = vec![if fixed_cells { min_h } else { 0 }; rows];
    let mut sizes = Vec::with_capacity(n);
    for (i, image) in images.iter().enumerate() {
        let (w, h) = match (uniform, layout) {
            (true, "vertical") => scale::fit(image, min_w, image.h),
            (true, "horizontal") => scale::fit(image, image.w, min_h),
            (true, "grid") => scale::fit(image, min_w, min_h),
            _ => (image.w, image.h),
        };
        sizes.push((w, h));
        widths[i % cols] = widths[i % cols].max(w);
        heights[i / cols] = heights[i / cols].max(h);
    }
    let w = widths.iter().sum::<usize>() + (cols - 1) * gap;
    let h = heights.iter().sum::<usize>() + (rows - 1) * gap;
    if w.max(h) > MAX_EDGE || w * h > MAX_AREA {
        return None;
    }
    let mut canvas = Image {
        w,
        h,
        rgb: vec![bg; w * h * 3],
    };
    for (i, (image, (width, height))) in images.iter().zip(sizes).enumerate() {
        let (col, row) = (i % cols, i / cols);
        let x = widths[..col].iter().sum::<usize>() + col * gap + (widths[col] - width) / 2;
        let y = heights[..row].iter().sum::<usize>() + row * gap + (heights[row] - height) / 2;
        scale::draw(&mut canvas, image, x, y, width, height);
    }
    Some(canvas)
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
    let settings = match std::env::var("VOXNIP_PLUGIN_SETTINGS") {
        Ok(json) => serde_json::from_str(&json).ok()?,
        Err(std::env::VarError::NotPresent) => serde_json::json!({}),
        Err(_) => return None,
    };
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
mod tests;
