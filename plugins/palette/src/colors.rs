use crate::rgb::Image;

mod strip;
#[cfg(test)]
mod tests;

type Rgb = [u8; 3];

fn linear(v: u8) -> f64 {
    let t = f64::from(v) / 255.0;
    if t <= 0.04045 {
        t / 12.92
    } else {
        ((t + 0.055) / 1.055).powf(2.4)
    }
}

pub fn luminance(color: Rgb) -> f64 {
    let [r, g, b] = color.map(linear);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

// Use Oklab to compare swatches. The exported values remain sRGB.
#[derive(Clone, Copy)]
struct Color {
    rgb: Rgb,
    l: f64,
    a: f64,
    b: f64,
}

impl Color {
    fn new(rgb: Rgb) -> Self {
        let [r, g, b] = rgb.map(linear);
        let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
        let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
        let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
        Self {
            rgb,
            l: 0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
            a: 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
            b: 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s,
        }
    }

    fn chroma(self) -> f64 {
        (self.a * self.a + self.b * self.b).sqrt()
    }

    fn distance(self, other: Self) -> f64 {
        ((self.l - other.l).powi(2) + (self.a - other.a).powi(2) + (self.b - other.b).powi(2))
            .sqrt()
    }

    fn separation(self, palette: &[Self]) -> f64 {
        palette
            .iter()
            .map(|&other| self.distance(other))
            .fold(1.0, f64::min)
    }
}

#[derive(Clone, Default)]
struct Bucket {
    n: u32,
    sum: [u64; 3],
    rgb: Rgb,
    error: u32,
    outside_corners: bool,
}

fn bucket([r, g, b]: Rgb) -> usize {
    ((r as usize >> 3) << 10) | ((g as usize >> 3) << 5) | (b as usize >> 3)
}

// Visit every pixel so narrow accents aren't lost to a sampling stride.
// The centroid ranks real pixels; a near tie must not invent a brand color.
fn candidates(image: &Image, count: usize) -> Vec<(Color, f64)> {
    let mut bins = vec![Bucket::default(); 1 << 15];
    let inner_x = image.width / 10..image.width - image.width / 10;
    let inner_y = image.height / 10..image.height - image.height / 10;
    for (y, row) in image.pixels.chunks_exact(image.width).enumerate() {
        for (x, &rgb) in row.iter().enumerate() {
            let bin = &mut bins[bucket(rgb)];
            // Favor flat UI fills over single-pixel color fringing around text.
            let flat = x > 0
                && row[x - 1] == rgb
                && y > 0
                && image.pixels[(y - 1) * image.width + x] == rgb;
            let weight = if flat { 8 } else { 1 };
            bin.n += weight;
            bin.outside_corners |= inner_x.contains(&x) || inner_y.contains(&y);
            for (sum, v) in bin.sum.iter_mut().zip(rgb) {
                *sum += u64::from(v) * u64::from(weight);
            }
        }
    }
    // With fewer occupied buckets than slots, distinguish even neighboring
    // shades before deriving any new ones. At most six 8×8×8 bins are active.
    if bins.iter().filter(|b| b.n > 0).count() < count {
        let mut exact = std::collections::BTreeMap::new();
        for &rgb in &image.pixels {
            *exact.entry(rgb).or_insert(0u32) += 1;
        }
        return exact.into_iter().map(|(rgb, n)| weighted(rgb, n)).collect();
    }
    for bin in bins.iter_mut().filter(|b| b.n > 0) {
        bin.sum = bin
            .sum
            .map(|v| (v + u64::from(bin.n) / 2) / u64::from(bin.n));
        bin.error = u32::MAX;
    }
    for &rgb in &image.pixels {
        let bin = &mut bins[bucket(rgb)];
        let error = rgb
            .into_iter()
            .zip(bin.sum)
            .map(|(v, mean)| u32::from(v).abs_diff(mean as u32).pow(2))
            .sum::<u32>();
        if (error, rgb) < (bin.error, bin.rgb) {
            bin.rgb = rgb;
            bin.error = error;
        }
    }
    bins.into_iter()
        .filter(|b| b.n > 0)
        .map(|bin| {
            let (color, mut weight) = weighted(bin.rgb, bin.n);
            // A small neutral resize handle confined to the corners can
            // otherwise beat much larger fills through contrast alone.
            if !bin.outside_corners
                && bin.n as usize * 200 < image.pixels.len()
                && color.l < 0.6
                && color.chroma() < 0.025
            {
                weight *= 0.05;
            }
            (color, weight)
        })
        .collect()
}

fn weighted(rgb: Rgb, area: u32) -> (Color, f64) {
    let color = Color::new(rgb);
    // Compress area differences so a small saturated accent can still compete.
    let weight = f64::from(area).cbrt() * (1.0 + 7.0 * color.chroma());
    (color, weight)
}

fn accents(image: &Image, count: usize) -> Vec<Color> {
    let mut remaining = candidates(image, count);
    let mut palette = Vec::new();
    while palette.len() < count && !remaining.is_empty() {
        let (index, _) = remaining
            .iter()
            .enumerate()
            .map(|(i, &(color, weight))| {
                let d = color.separation(&palette);
                // Penalize near-duplicates more strongly than distinct colors.
                (i, d * d.min(0.1) * weight)
            })
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap();
        palette.push(remaining.swap_remove(index).0);
    }
    palette
}

// Interpolate in sRGB to keep the hue and stay in gamut. Bias toward
// even spacing in the final strip, including black and white inputs.
fn extend(palette: &mut Vec<Color>, count: usize) {
    let seed = palette
        .iter()
        .max_by(|a, b| a.chroma().total_cmp(&b.chroma()))
        .unwrap()
        .rgb;
    let ramp: Vec<_> = [0.0, 255.0]
        .into_iter()
        .flat_map(|target| {
            (1..=46).map(move |i| {
                Color::new(seed.map(|v| {
                    let v = f64::from(v);
                    (v + (target - v) * f64::from(i) / 50.0).round() as u8
                }))
            })
        })
        .collect();
    while palette.len() < count {
        let score = |c: &Color| {
            let position = c.l * (count as f64 - 1.0);
            c.separation(palette) * (1.0 - 0.5 * (position - position.round()).abs())
        };
        palette.push(
            *ramp
                .iter()
                .max_by(|a, b| score(a).total_cmp(&score(b)))
                .unwrap(),
        );
    }
}

// Keep the dark and light endpoints. Neighboring midtones may trade
// places when this smooths the transitions without a large lightness jump.
fn order(palette: &mut [Color]) {
    palette.sort_by(|a, b| a.l.total_cmp(&b.l));
    let mut i = 1;
    while i + 2 < palette.len() {
        let a = palette[i - 1];
        let b = palette[i];
        let c = palette[i + 1];
        let d = palette[i + 2];
        let gap = c.l - b.l;
        if gap < 0.1 && a.distance(c) + b.distance(d) + gap < a.distance(b) + c.distance(d) {
            palette.swap(i, i + 1);
            i += 1;
        }
        i += 1;
    }
}

pub fn select(image: &Image, count: usize) -> Vec<Rgb> {
    debug_assert_eq!(image.width * image.height, image.pixels.len());
    if let Some(strip) = strip::read(image, count) {
        return strip;
    }
    let mut palette = accents(image, count);
    if palette.len() < count {
        extend(&mut palette, count);
    }
    order(&mut palette);
    palette.into_iter().map(|c| c.rgb).collect()
}
