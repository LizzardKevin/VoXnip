use super::{Color, Image, Rgb};

struct Block {
    center: usize,
    width: usize,
    color: Rgb,
}

fn near(a: Rgb, b: Rgb, tolerance: u8) -> bool {
    a.into_iter()
        .zip(b)
        .all(|(x, y)| x.abs_diff(y) <= tolerance)
}

// Ignore narrow gaps and edge smoothing. The broad spans must have
// comparable sizes, distinct fills and little space between them.
fn runs(length: usize, pixel: impl Fn(usize) -> Rgb) -> Vec<Block> {
    let mut spans = Vec::new();
    let mut start = 0;
    while start < length {
        let anchor = pixel(start);
        let mut end = start + 1;
        while end < length && near(anchor, pixel(end), 4) {
            end += 1;
        }
        if (end - start) * 20 >= length {
            let center = (start + end) / 2;
            spans.push(Block {
                center,
                width: end - start,
                color: pixel(center),
            });
        }
        start = end;
    }
    let widest = spans.iter().map(|s| s.width).max().unwrap_or(0);
    spans.retain(|s| s.width * 3 >= widest * 2);
    if spans.len() < 5 || spans.iter().map(|s| s.width).sum::<usize>() * 5 < length * 3 {
        return Vec::new();
    }
    for (i, s) in spans.iter().enumerate() {
        if spans[..i]
            .iter()
            .any(|other| near(s.color, other.color, 10))
            || (i > 0 && (s.center - spans[i - 1].center) * 2 > 3 * widest)
        {
            return Vec::new();
        }
    }
    spans
}

// Require consistent geometry AND colors across a substantial band,
// so a stripe, a text baseline or a continuous gradient cannot qualify.
fn band(length: usize, depth: usize, pixel: impl Fn(usize, usize) -> Rgb) -> (usize, Vec<Rgb>) {
    let mut best = (0, Vec::new());
    let mut first: Vec<Block> = Vec::new();
    let mut streak = 0;
    let steps = depth.min(48);
    let position = |i: usize| (2 * i + 1) * depth / (2 * steps);
    for i in 0..steps {
        let y = position(i);
        let line = runs(length, |x| pixel(x, y));
        if !line.is_empty()
            && first.len() == line.len()
            && first.iter().zip(&line).all(|(a, b)| {
                a.center.abs_diff(b.center) * 4 <= a.width && near(a.color, b.color, 5)
            })
        {
            streak += 1;
        } else {
            first = line;
            streak = 1;
        }
        if streak >= 3 && streak * 8 >= steps {
            let score = first.iter().map(|s| s.width).sum::<usize>() * streak * depth / steps;
            if score > best.0 {
                let middle = position(i - streak / 2);
                best = (
                    score,
                    first
                        .iter()
                        .map(|s| {
                            let color = pixel(s.center, middle);
                            if near(color, s.color, 5) {
                                color
                            } else {
                                s.color
                            }
                        })
                        .collect(),
                );
            }
        }
    }
    best
}

// Keep the source order and endpoints. Thin out crowded parts of the
// ramp, or insert intermediate shades when more stops are requested.
pub(super) fn read(image: &Image, count: usize) -> Option<Vec<Rgb>> {
    let horizontal = band(image.width, image.height, |x, y| {
        image.pixels[y * image.width + x]
    });
    let vertical = band(image.height, image.width, |y, x| {
        image.pixels[y * image.width + x]
    });
    let (_, colors) = if horizontal.0 >= vertical.0 {
        horizontal
    } else {
        vertical
    };
    if colors.is_empty() {
        return None;
    }
    let mut palette: Vec<_> = colors.into_iter().map(Color::new).collect();
    while palette.len() > count {
        let score = |i: usize| {
            let left = palette[i - 1].distance(palette[i]);
            let right = palette[i + 1].distance(palette[i]);
            left.min(right) + left + right - palette[i - 1].distance(palette[i + 1])
        };
        let index = (1..palette.len() - 1).min_by(|&a, &b| score(a).total_cmp(&score(b)))?;
        palette.remove(index);
    }
    while palette.len() < count {
        let (i, mid, _) = palette
            .windows(2)
            .enumerate()
            .map(|(i, pair)| {
                let [a, b] = [pair[0].rgb, pair[1].rgb];
                let mid = Color::new(std::array::from_fn(|k| a[k].midpoint(b[k])));
                (i, mid, mid.separation(&palette))
            })
            .max_by(|a, b| a.2.total_cmp(&b.2))?;
        if palette.iter().any(|c| c.rgb == mid.rgb) {
            return None;
        }
        palette.insert(i + 1, mid);
    }
    Some(palette.into_iter().map(|c| c.rgb).collect())
}
