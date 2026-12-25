use crate::pixels::Image;
use serde_json::{json, Value};
use windows::{
    core::Result,
    Foundation::Rect,
    Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap},
    Media::Ocr::OcrEngine,
    Security::Cryptography::CryptographicBuffer,
    Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
};

pub fn read_image(image: Image) -> std::result::Result<Value, &'static str> {
    let settings = std::env::var("VOXNIP_PLUGIN_SETTINGS")
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok());
    let language = settings
        .as_ref()
        .and_then(|s| s["language"].as_str())
        .unwrap_or("auto");
    read_language(image, language)
}

pub fn read_language(image: Image, language: &str) -> std::result::Result<Value, &'static str> {
    unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.map_err(|_| "unavailable")?;
    let result = recognize(image, language);
    unsafe { RoUninitialize() };
    result
}

fn engines(language: &str) -> std::result::Result<(OcrEngine, Option<OcrEngine>), &'static str> {
    let installed = OcrEngine::AvailableRecognizerLanguages().map_err(|_| "unavailable")?;
    let find = |prefix: &str| {
        (&installed)
            .into_iter()
            .find(|lang| {
                lang.LanguageTag()
                    .is_ok_and(|tag| tag.to_string().starts_with(prefix))
            })
            .and_then(|lang| OcrEngine::TryCreateFromLanguage(&lang).ok())
    };
    let chinese = || find("zh-Hans").or_else(|| find("zh-"));
    if language != "auto" {
        let engine = match language {
            "zh" => chinese(),
            "en" | "ja" | "fr" | "ko" | "es" => find(&format!("{language}-")),
            _ => None,
        };
        return Ok((engine.ok_or("unavailable")?, None));
    }
    let english = find("en-");
    if let Some(primary) = chinese() {
        return Ok((primary, english));
    }
    let primary = english
        .or_else(|| OcrEngine::TryCreateFromUserProfileLanguages().ok())
        .ok_or("unavailable")?;
    Ok((primary, None))
}

fn recognize(image: Image, language: &str) -> std::result::Result<Value, &'static str> {
    let (primary, secondary) = engines(language)?;
    let original = [image.width, image.height];
    let Some((content, origin)) = trim_margins(image) else {
        return Ok(json!({"text":"","words":[]}));
    };
    let size = [content.width, content.height];
    let (bitmap, scaled) = bitmap(content).map_err(|_| "failed")?;
    let mapping = Mapping {
        original,
        origin,
        size,
        scaled,
    };
    let lines = read(&primary, &bitmap).map_err(|_| "failed")?;
    let mut latin = Vec::new();
    if let Some(secondary) = secondary.and_then(|eng| read(&eng, &bitmap).ok()) {
        if lines.is_empty() {
            return Ok(join_lines(&secondary, &[], mapping));
        }
        latin.extend(
            secondary
                .into_iter()
                .flatten()
                .filter(|w| w.text.is_ascii()),
        );
        latin.sort_by(|a, b| a.rect.Y.total_cmp(&b.rect.Y));
    }
    Ok(join_lines(&lines, &latin, mapping))
}

struct Word {
    text: String,
    rect: Rect,
    angle: f32,
}

fn read(engine: &OcrEngine, bitmap: &SoftwareBitmap) -> Result<Vec<Vec<Word>>> {
    let result = engine.RecognizeAsync(bitmap)?.join()?;
    let angle = result.TextAngle().and_then(|a| a.Value()).unwrap_or(0.0) as f32;
    let mut lines = Vec::new();
    for line in result.Lines()? {
        let mut words = Vec::new();
        for word in line.Words()? {
            words.push(Word {
                text: word.Text()?.to_string(),
                rect: word.BoundingRect()?,
                angle,
            });
        }
        lines.push(words);
    }
    Ok(lines)
}

// Windows may split a Latin word into multiple tokens when reading Chinese.
// Only substitute English text over an entire matching span of ASCII tokens.
fn aligned<'a>(words: &[Word], latin: &'a [Word], tolerance: f32) -> Option<(&'a Word, usize)> {
    let first = &words[0];
    if !first.text.is_ascii() {
        return None;
    }
    let start = latin.partition_point(|word| word.rect.Y < first.rect.Y - tolerance);
    for candidate in &latin[start..] {
        let area = candidate.rect;
        if area.Y > first.rect.Y + tolerance {
            break;
        }
        if (area.X - first.rect.X).abs() > tolerance {
            continue;
        }
        for (n, word) in words.iter().enumerate() {
            let diff = word.rect.X + word.rect.Width - (area.X + area.Width);
            if !word.text.is_ascii() || diff > tolerance {
                break;
            }
            if diff.abs() <= tolerance {
                return Some((candidate, n + 1));
            }
        }
    }
    None
}

#[derive(Clone, Copy)]
struct Mapping {
    original: [usize; 2],
    origin: [isize; 2],
    size: [usize; 2],
    scaled: [usize; 2],
}

impl Mapping {
    fn bounds(&self, word: &Word) -> Option<[usize; 4]> {
        let rect = word.rect;
        if rect.Width <= 0.0 || rect.Height <= 0.0 {
            return None;
        }
        // The recognizer straightens the text about the bitmap center. Restore
        // its angle only after matching words and spaces along the baseline.
        let (sin, cos) = word.angle.to_radians().sin_cos();
        let cx = self.scaled[0] as f32 / 2.0;
        let cy = self.scaled[1] as f32 / 2.0;
        let dx = rect.X + rect.Width / 2.0 - cx;
        let dy = rect.Y + rect.Height / 2.0 - cy;
        let width = rect.Width * cos.abs() + rect.Height * sin.abs();
        let height = rect.Height * cos.abs() + rect.Width * sin.abs();
        let left = cx + dx * cos - dy * sin - width / 2.0;
        let top = cy + dx * sin + dy * cos - height / 2.0;

        // Windows reports coordinates in the resized crop. Round outwards on each
        // axis independently, since the shorter edge may have been rounded down.
        let axis = |i: usize, start: f32, length: f32| {
            let project = |p: f32| {
                let pixel = p.clamp(0.0, self.scaled[i] as f32) as f64;
                let position = pixel * self.size[i] as f64 / self.scaled[i] as f64;
                (position + self.origin[i] as f64).clamp(0.0, self.original[i] as f64)
            };
            let first = project(start).floor() as usize;
            let end = project(start + length).ceil() as usize;
            (first < end).then(|| (first, end - first))
        };
        let (x, w) = axis(0, left, width)?;
        let (y, h) = axis(1, top, height)?;
        Some([x, y, w, h])
    }
}

fn join_lines(lines: &[Vec<Word>], latin: &[Word], mapping: Mapping) -> Value {
    let mut text = String::new();
    let mut boxes = Vec::new();
    let mut line = 0;
    for words in lines {
        let mut index = 0;
        let mut right = None;
        while index < words.len() {
            let first = &words[index];
            let tolerance = first.rect.Height * 0.22;
            let (word, count) = aligned(&words[index..], latin, tolerance).unwrap_or((first, 1));
            index += count;
            let Some([x, y, w, h]) = mapping.bounds(word) else {
                continue;
            };
            let token = word.text.trim();
            if token.is_empty() {
                continue;
            }
            match right {
                None if line > 0 => text.push('\n'),
                Some(end) if word.rect.X - end > tolerance => text.push(' '),
                _ => {}
            }
            text.push_str(token);
            boxes.push(json!({"text":token, "x":x, "y":y, "w":w, "h":h, "line":line}));
            right = Some(word.rect.X + word.rect.Width);
        }
        if right.is_some() {
            line += 1;
        }
    }
    json!({"text":text, "words":boxes})
}

// Small labels may disappear in a wide, mostly uniform screenshot. Remove
// identical background margins before deciding how much to magnify the text.
fn trim_margins(image: Image) -> Option<(Image, [isize; 2])> {
    let Image {
        width,
        height,
        gray,
    } = image;
    let background = gray[0];
    let (mut left, mut top, mut right, mut bottom) = (width, height, 0, 0);
    for (y, row) in gray.chunks_exact(width).enumerate() {
        if let Some(x) = row.iter().position(|&value| value != background) {
            top = top.min(y);
            left = left.min(x);
            right = right.max(row.iter().rposition(|&value| value != background)? + 1);
            bottom = y + 1;
        }
    }
    if bottom == 0 {
        return None;
    }
    // Leave room for text touching a selection edge, even if the original
    // screenshot has no margin there. Only the OCR bitmap gets this padding.
    const PAD: usize = 12;
    let stride = right - left + 2 * PAD;
    let rows = bottom - top + 2 * PAD;
    let mut cropped = vec![background; stride * rows];
    for (src, dst) in gray[top * width..bottom * width]
        .chunks_exact(width)
        .zip(cropped.chunks_exact_mut(stride).skip(PAD))
    {
        dst[PAD..stride - PAD].copy_from_slice(&src[left..right]);
    }
    let content = Image {
        width: stride,
        height: rows,
        gray: cropped,
    };
    Some((
        content,
        [left as isize - PAD as isize, top as isize - PAD as isize],
    ))
}

fn bitmap(image: Image) -> Result<(SoftwareBitmap, [usize; 2])> {
    let limit = OcrEngine::MaxImageDimension()? as usize;
    let edge = image.width.max(image.height);
    let target = match edge {
        1..=1200 => edge * 3,
        1201..=2200 => edge * 2,
        _ => edge,
    }
    .min(limit);
    let width = (image.width * target / edge).max(1);
    let height = (image.height * target / edge).max(1);
    let pixels = if edge == target {
        image.gray
    } else {
        scaled(&image, width, height)
    };
    let data = CryptographicBuffer::CreateFromByteArray(&pixels)?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
        &data,
        BitmapPixelFormat::Gray8,
        width as i32,
        height as i32,
    )?;
    Ok((bitmap, [width, height]))
}

fn scaled(image: &Image, width: usize, height: usize) -> Vec<u8> {
    // Sample at pixel centers to keep small strokes smooth at the new size.
    let axis = |old: usize, new: usize| {
        (0..new).map(move |i| {
            let p = ((i as f32 + 0.5) * old as f32 / new as f32 - 0.5).max(0.0);
            let left = p as usize;
            (left, (left + 1).min(old - 1), p.fract())
        })
    };
    let xs: Vec<_> = axis(image.width, width).collect();
    let mut pixels = Vec::with_capacity(width * height);
    for (y0, y1, dy) in axis(image.height, height) {
        for &(x0, x1, dx) in &xs {
            let row = |y: usize| {
                let offset = y * image.width;
                image.gray[offset + x0] as f32 * (1.0 - dx) + image.gray[offset + x1] as f32 * dx
            };
            pixels.push((row(y0) * (1.0 - dy) + row(y1) * dy + 0.5) as u8);
        }
    }
    pixels
}
#[cfg(test)]
mod tests {
    use super::*;

    fn word(text: &str, x: f32, y: f32, width: f32) -> Word {
        Word {
            text: text.into(),
            angle: 0.0,
            rect: Rect {
                X: x,
                Y: y,
                Width: width,
                Height: 20.0,
            },
        }
    }

    #[test]
    fn only_replaces_english_at_matching_locations_and_preserves_line_breaks() {
        let lines = vec![
            vec![
                word("中", 0., 0., 20.),
                word("文", 20., 0., 20.),
                word("Wi", 50., 0., 18.),
                word("nd", 70., 0., 18.),
                word("ows", 90., 0., 30.),
            ],
            vec![word("HeIIo", 50., 40., 70.), word("World!", 130., 40., 60.)],
        ];
        let latin = [
            word("XX", 0., 0., 40.),
            word("Windows", 50., 0., 70.),
            word("Hello", 50., 40., 70.),
            word("W", 130., 40., 18.),
        ];
        let mapping = Mapping {
            original: [200, 100],
            origin: [20, 30],
            size: [100, 30],
            scaled: [200, 60],
        };
        let reply = join_lines(&lines, &latin, mapping);
        assert_eq!(reply["text"], "中文 Windows\nHello World!");
        assert_eq!(
            reply["words"],
            json!([
                {"text":"中","x":20,"y":30,"w":10,"h":10,"line":0},
                {"text":"文","x":30,"y":30,"w":10,"h":10,"line":0},
                {"text":"Windows","x":45,"y":30,"w":35,"h":10,"line":0},
                {"text":"Hello","x":45,"y":50,"w":35,"h":10,"line":1},
                {"text":"World!","x":85,"y":50,"w":30,"h":10,"line":1},
            ])
        );
        assert_eq!(
            join_lines(&lines, &[], mapping)["text"],
            "中文 Windows\nHeIIo World!"
        );
    }

    #[test]
    fn clips_to_original_bounds_and_skips_empty_lines_after_resizing() {
        let mapping = Mapping {
            original: [9013, 80],
            origin: [12, 17],
            size: [9001, 63],
            scaled: [4500, 31],
        };
        let lines = vec![
            vec![word("out", -20., 0., 20.), word("empty", 500., 5., 0.)],
            vec![word("left", -0.5, -1., 1.)],
            vec![word(" ", 17., 5., 100.)],
            vec![word("right", 4498.5, 30., 80.)],
        ];
        assert_eq!(
            join_lines(&lines, &[], mapping),
            json!({
                "text":"left\nright",
                "words":[
                    {"text":"left","x":12,"y":17,"w":2,"h":39,"line":0},
                    {"text":"right","x":9009,"y":77,"w":4,"h":3,"line":1},
                ],
            })
        );
    }

    #[test]
    fn restores_the_windows_text_angle_and_clips_padding_at_selection_edges() {
        let mapping = Mapping {
            original: [976, 176],
            origin: [-12, -12],
            size: [1000, 200],
            scaled: [1000, 200],
        };
        let mut label = word("Hello", 10., 40., 80.);
        label.angle = 4.0;
        assert_eq!(mapping.bounds(&label), Some([1, 0, 83, 20]));
        assert_eq!(
            mapping.bounds(&word("World", 910., 180., 90.)),
            Some([898, 168, 78, 8])
        );
    }

    #[test]
    fn removes_large_blank_borders_without_cutting_off_the_last_ink_pixel() {
        let mut image = Image {
            width: 4096,
            height: 40,
            gray: vec![255; 4096 * 40],
        };
        assert!(trim_margins(Image {
            width: 1,
            height: 1,
            gray: vec![0]
        })
        .is_none());
        image.gray[4096 * 20 + 4095] = 0;
        let (cropped, origin) = trim_margins(image).unwrap();
        assert_eq!(origin, [4083, 8]);
        assert_eq!((cropped.width, cropped.height), (25, 25));
        assert_eq!(cropped.gray[25 * 12 + 12], 0);
    }

    #[test]
    fn enlarging_small_text_keeps_pixel_centers_and_the_edge_pixels() {
        let image = Image {
            width: 2,
            height: 1,
            gray: vec![0, 255],
        };
        assert_eq!(scaled(&image, 6, 1), [0, 0, 85, 170, 255, 255]);
    }
}
