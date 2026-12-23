//! Match translated lines to visible ink, in physical crop pixels.
use super::{processing::cover, *};
use crate::{markup::Style, output::Image};

#[derive(Clone, Copy)]
struct Line {
    ink: Area,
    paper: u32,
    color: u32,
}

fn distance(a: u32, b: u32) -> u32 {
    [0u32, 8, 16]
        .into_iter()
        .map(|s| ((a >> s) & 255u32).abs_diff((b >> s) & 255u32))
        .max()
        .unwrap()
}

// The most frequent actual pixel avoids blending glyph edges into the background.
// Bound both memory and work even on a photographic or multi-monitor crop.
fn dominant(pixels: impl Iterator<Item = u32>) -> Option<u32> {
    let mut counts = std::collections::HashMap::new();
    let mut best = None;
    let mut max = 0;
    for pixel in pixels.take(8192) {
        let count = counts.entry(pixel).or_insert(0);
        *count += 1;
        if *count > max {
            best = Some(pixel);
            max = *count;
        }
    }
    best
}

fn scan(image: &Image, crop: Area, area: Area) -> Vec<Line> {
    let row = |y: i32| {
        let offset = ((y - crop.y) as usize) * image.width as usize + (area.x - crop.x) as usize;
        &image.pixels[offset..offset + area.width as usize]
    };
    let mut bands: Vec<(Area, u32)> = Vec::new();
    for y in area.y..area.bottom() {
        let pixels = row(y);
        let paper = dominant(
            pixels
                .iter()
                .step_by((pixels.len() / 128).max(1))
                .map(|p| p & 0xffffff),
        )
        .unwrap();
        let mut ink = pixels
            .iter()
            .enumerate()
            .filter(|(_, p)| distance(**p, paper) > 22);
        let Some((left, _)) = ink.next() else {
            continue;
        };
        let right = ink.next_back().map_or(left, |(i, _)| i);
        let span = Area::new(area.x + left as i32, y, (right - left + 1) as i32, 1);
        if let Some((prev, bg)) = bands.last_mut() {
            if y - prev.bottom() <= 1 && distance(*bg, paper) < 18 {
                *prev = prev.union(span);
                continue;
            }
        }
        bands.push((span, paper));
    }
    bands
        .into_iter()
        .filter(|(r, _)| r.height >= 3 && r.width >= 2)
        .map(|(ink, paper)| {
            let pixels = || {
                (ink.y..ink.bottom()).flat_map(|y| {
                    let start = (ink.x - area.x) as usize;
                    row(y)[start..start + ink.width as usize]
                        .iter()
                        .map(|p| p & 0xffffff)
                })
            };
            let peak = pixels().map(|p| distance(p, paper)).max().unwrap();
            let color =
                dominant(pixels().filter(|p| distance(*p, paper) >= peak * 3 / 4)).unwrap_or(paper);
            Line { ink, paper, color }
        })
        .collect()
}

pub(super) fn overlay(
    image: Option<&Image>,
    crop: Area,
    area: Area,
    text: &str,
    selected: &[Area],
    at: u64,
) -> Vec<Mark> {
    let Some(image) = image.filter(|im| (im.width, im.height) == (crop.width, crop.height)) else {
        return vec![];
    };
    // Partial first and last OCR rows must never erase unselected neighbours.
    if selected.len() > 1 {
        let values: Vec<_> = text.lines().filter(|s| !s.trim().is_empty()).collect();
        if values.len() != selected.len() {
            return vec![];
        }
        let mut batch = vec![];
        for (row, value) in selected.iter().zip(values) {
            let Some(part) = row.intersection(area) else {
                return vec![];
            };
            let marks = compose(image, crop, part, value, at);
            if marks.is_empty() {
                return vec![];
            }
            batch.extend(marks);
        }
        return batch;
    }
    compose(image, crop, area, text, at)
}

fn compose(image: &Image, crop: Area, area: Area, text: &str, at: u64) -> Vec<Mark> {
    let lines = scan(image, crop, area);
    let words: Vec<_> = text
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let mut marks = vec![];
    let mut add = |line: Line, value: &str, bounds: Area, height: i32| {
        let font = (height * 6 / 5).clamp(8, 256);
        let rect = line.ink.inset(-1).intersection(area).unwrap();
        let pad = (font * 3 / 4 - height / 2).max(0);
        let top = (line.ink.y - pad).max(bounds.y);
        let bottom = (line.ink.bottom() + pad).min(bounds.bottom());
        let style = Style {
            color: line.color,
            font,
            bold: false,
            ..Style::default()
        };
        let mut mark = Mark::new(Tool::Text, Point(line.ink.x, top).into(), &style, at);
        mark.fixed = true;
        mark.text_box = Some((line.ink.width, bottom - top));
        mark.text = value.to_owned();
        // Use the same rasterizer as export. Font size alone cannot align
        // different scripts, and a long translation may have been shrunk.
        if let Some((mut visible, actual, mut used)) = mark.text_ink() {
            if visible.h > line.ink.height {
                mark.style.font =
                    ((actual * line.ink.height + visible.h / 2) / visible.h).clamp(4, 256);
                if let Some((new, _, h)) = mark.text_ink() {
                    used = h;
                    visible = new;
                }
            }
            let shift = line.ink.center().1 - (visible.y + visible.h / 2);
            mark.text_box = Some((line.ink.width, used));
            mark.a.y += shift.clamp(bounds.y - top, bounds.bottom() - used - top);
        }
        marks.push(cover(rect, line.paper, at));
        marks.push(mark);
    };
    if lines.len() == words.len() && !lines.is_empty() {
        for (i, (line, value)) in lines.iter().zip(words).enumerate() {
            let top = if i == 0 {
                crop.y
            } else {
                (lines[i - 1].ink.bottom() + line.ink.y) / 2
            };
            let bottom = lines
                .get(i + 1)
                .map_or(crop.bottom(), |next| (line.ink.bottom() + next.ink.y) / 2);
            add(
                *line,
                value,
                Area::new(area.x, top, area.width, bottom - top),
                line.ink.height,
            );
        }
    } else if let Some(reference) = lines.iter().max_by_key(|l| l.ink.width) {
        // Translation may merge or split sentences. Never assign the wrong sentence to a row.
        let ink = lines.iter().fold(reference.ink, |r, l| r.union(l.ink));
        add(Line { ink, ..*reference }, text, crop, reference.ink.height);
    }
    marks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translated_lines_retain_their_color_size_and_position() {
        let crop = Area::new(135, 205, 640, 180);
        let mut image = Image {
            width: crop.width,
            height: crop.height,
            pixels: vec![0xff172339; 640 * 180],
        };
        image.pixels[640 * 100..].fill(0xfff4f0e8);
        let mut source = Doc::default();
        source.fix_crop(crop.into());
        for (label, offset, font, color) in [
            ("Open settings", 14, 48, 0x70ded0),
            ("Save changes", 116, 24, 0xb23a23),
        ] {
            let mut mark = Mark::new(
                Tool::Text,
                crop.pos().offset(36, offset).into(),
                &Style {
                    font,
                    color,
                    bold: false,
                    ..Style::default()
                },
                0,
            );
            mark.text = label.into();
            assert!(source.add(mark));
        }
        assert!(source.render(&mut image.pixels, crop.into(), None, None));
        let original = scan(&image, crop, crop);
        let selected = [
            Area::new(crop.x + 170, crop.y, 250, 100),
            Area::new(crop.x + 20, crop.y + 100, 68, 80),
        ];
        let partial = overlay(Some(&image), crop, crop, "设置\n保存", &selected, 1);
        assert_eq!(partial.len(), 4);
        for (pair, row) in partial.as_chunks::<2>().0.iter().zip(selected) {
            assert!(pair[0].a.x >= row.x && pair[0].b.x <= row.right());
        }
        assert!(overlay(Some(&image), crop, crop, "合并", &selected, 1).is_empty());
        let marks = overlay(Some(&image), crop, crop, "打开设置\n保存更改", &[], 1);
        assert_eq!(marks.len(), 4);
        let mut translated = Doc::default();
        translated.fix_crop(crop.into());
        assert!(translated.add_batch(marks));
        let save = |name: &str, im: &Image| {
            if let Some(dir) = std::env::var_os("VOXNIP_TEST_ACTIONS") {
                std::fs::write(std::path::Path::new(&dir).join(name), im.png().unwrap()).unwrap();
            }
        };
        save("line-source.png", &image);
        assert!(translated.render(&mut image.pixels, crop.into(), None, None));
        save("line-translated.png", &image);
        let result = scan(&image, crop, crop);
        assert_eq!(result.len(), 2);
        for (a, b) in original.iter().zip(result) {
            assert_eq!(a.paper, b.paper);
            assert!(distance(a.color, b.color) < 4);
            assert!(a.ink.x.abs_diff(b.ink.x) <= 4);
            assert!(a.ink.center().1.abs_diff(b.ink.center().1) <= 4);
            assert!(
                a.ink.height.abs_diff(b.ink.height) <= 5,
                "{} vs {}",
                a.ink.height,
                b.ink.height
            );
        }
    }
}
