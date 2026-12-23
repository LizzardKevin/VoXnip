#[path = "../../pixels.rs"]
mod pixels;

use pixels::Image;

fn main() {
    pixels::run(|mut image| {
        let mut results = Vec::new();
        scan(&image, 1, &mut results);
        if let Some(level) = edge_threshold(&image) {
            for pixel in &mut image.gray {
                *pixel = if *pixel <= level { 0 } else { 255 };
            }
            // Double small selections without smoothing away single-pixel modules.
            let scale = if image.gray.len() <= 1024 * 1024 {
                2
            } else {
                1
            };
            scan(&image, scale, &mut results);
            if image.width.max(image.height) <= 512 {
                for ink in [0, 255] {
                    if results.is_empty() {
                        scan_square(&image, ink, &mut results);
                    }
                }
            }
        }
        results.sort_by_key(|(y, x, _)| (*y, *x));
        if std::env::var("VOXNIP_PLUGIN_SETTINGS")
            .ok()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
            .is_some_and(|s| s["firstOnly"] == true)
        {
            results.truncate(1);
        }
        Ok(results
            .into_iter()
            .map(|(_, _, text)| text)
            .collect::<Vec<_>>()
            .join("\n"))
    });
}

// At fractional zoom the finder bars may differ by a whole pixel. Trim any
// plain margin, then check the alternating timing row of a standard QR grid
// before sampling each module at its center and restoring equal widths.
fn scan_square(image: &Image, ink: u8, results: &mut Vec<(i32, i32, String)>) {
    let (mut left, mut top, mut right, mut bottom) = (image.width, image.height, 0, 0);
    for (i, &pixel) in image.gray.iter().enumerate() {
        if pixel == ink {
            let (x, y) = (i % image.width, i / image.width);
            left = left.min(x);
            top = top.min(y);
            right = right.max(x + 1);
            bottom = y + 1;
        }
    }
    if left >= right || right - left != bottom - top {
        return;
    }
    let side = right - left;
    for n in (21..side.min(178)).step_by(4) {
        for bias in [0, n] {
            let center = |i| ((2 * i + 1) * side + bias) / (2 * n);
            let sample = |x, y| image.gray[(top + center(y)) * image.width + left + center(x)];
            if !(7..n - 6).all(|x| sample(x, 6) != sample(x - 1, 6)) {
                continue;
            }
            let gray = (0..n * n).map(|i| sample(i % n, i / n)).collect();
            scan(
                &Image {
                    width: n,
                    height: n,
                    gray,
                },
                3,
                results,
            );
            if !results.is_empty() {
                return;
            }
        }
    }
}

// The page around a colored code can dominate the global histogram. Use
// the median midpoint of horizontal transitions to ignore flat backgrounds.
fn edge_threshold(image: &Image) -> Option<u8> {
    let mut counts = [0usize; 256];
    for row in image.gray.chunks_exact(image.width) {
        for pair in row.windows(2) {
            if pair[0] != pair[1] {
                counts[(pair[0] as usize + pair[1] as usize) / 2] += 1;
            }
        }
    }
    let mut median = counts.iter().sum::<usize>() / 2;
    for (level, count) in counts.into_iter().enumerate() {
        if median < count {
            return Some(level as u8);
        }
        median -= count;
    }
    None
}

fn scan(image: &Image, scale: usize, results: &mut Vec<(i32, i32, String)>) {
    let mut scanner = quircs::Quirc::new();
    // The finder needs a light pixel after the last dark run on each row.
    // Keep this synthetic border light even when scanning an inverted code.
    let width = image.width * scale + 2;
    let height = image.height * scale + 2;
    let mut padded = vec![255; width * height];
    for mask in [0, 255] {
        for y in 0..height - 2 {
            let start = (y + 1) * width + 1;
            let row = &mut padded[start..start + width - 2];
            let offset = y / scale * image.width;
            for (x, pixel) in row.iter_mut().enumerate() {
                *pixel = image.gray[offset + x / scale] ^ mask;
            }
        }
        for code in scanner.identify(width, height, &padded).flatten() {
            let Ok(data) = code.decode() else { continue };
            let Ok(text) = String::from_utf8(data.payload) else {
                continue;
            };
            let xs = code.corners.map(|p| (p.x - 1) / scale as i32);
            let ys = code.corners.map(|p| (p.y - 1) / scale as i32);
            let left = *xs.iter().min().unwrap();
            let top = *ys.iter().min().unwrap();
            let tolerance = (xs.iter().max().unwrap() - left) / 4;
            let seen = results.iter().any(|(y, x, prior)| {
                *prior == text && (x - left).abs() <= tolerance && (y - top).abs() <= tolerance
            });
            if !text.is_empty() && !seen {
                results.push((top, left, text));
            }
        }
    }
}
