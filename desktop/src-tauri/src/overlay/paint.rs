//! Transient UI pixels. These helpers receive only the presentation buffer,
//! never the source used by copy, save, pin or the colour sampler.
mod glass;
mod guides;
mod ink;
pub(super) use ink::{InkAction, InkPrompt};
#[cfg(test)]
mod tests;
mod tools;

use super::{
    layout::{Area, Point},
    screen::Screen,
    toolbar::{tr, Cmd, Face, Icon, Panel},
    Options,
};

pub struct Label {
    pub area: Area,
    pub text: String,
    pub size: i32,
    pub color: u32,
    pub left: bool,
}

pub struct Palette<'a> {
    pixels: &'a mut [u32],
    bounds: Area,
    pub(super) damage: super::graphics::Damage,
    pub(super) lenses: Option<&'a mut super::graphics::Lenses>,
    pub(super) previous_hover: Option<Option<Cmd>>,
    pub(super) light: Option<Point>,
    pub(super) retain_hint: bool,
    pub(super) glyphs: Option<&'a mut Vec<Glyph>>,
    pub labels: Vec<Label>,
}

fn icon_masks() -> &'static [u8] {
    use std::{io::Read, sync::LazyLock};
    static MASKS: LazyLock<Vec<u8>> = LazyLock::new(|| {
        let mut pixels = Vec::new();
        let bytes = include_bytes!(concat!(env!("OUT_DIR"), "/icons.deflate"));
        flate2::read::DeflateDecoder::new(&bytes[..])
            .read_to_end(&mut pixels)
            .expect("内置图标数据不完整");
        pixels
    });
    &MASKS
}

pub(super) fn mix(a: u32, b: u32, t: u32) -> u32 {
    let i = 256 - t;
    let rb = ((a & 0xff00ff) * i + (b & 0xff00ff) * t) >> 8;
    let g = ((a & 0xff00) * i + (b & 0xff00) * t) >> 8;
    0xff000000 | (rb & 0xff00ff) | (g & 0xff00)
}
pub(super) fn contrast(c: u32) -> u32 {
    if (c >> 16 & 255) * 299 + (c >> 8 & 255) * 587 + (c & 255) * 114 >= 154000 {
        0x111a24
    } else {
        0xffffff
    }
}

pub fn hsl(rgb: u32) -> (i32, i32, i32) {
    let [_, r, g, b] = rgb.to_be_bytes().map(|x| f32::from(x) / 255.);
    let top = r.max(g).max(b);
    let bottom = r.min(g).min(b);
    let d = top - bottom;
    let light = (top + bottom) * 0.5;
    if d == 0.0 {
        return (0, 0, (light * 100.).round() as i32);
    }
    let hue = if top == r {
        (g - b) / d
    } else if top == g {
        (b - r) / d + 2.
    } else {
        (r - g) / d + 4.
    };
    let saturation = d / (1. - (2. * light - 1.).abs());
    (
        ((hue * 60.).round() as i32).rem_euclid(360),
        (saturation * 100.).round() as i32,
        (light * 100.).round() as i32,
    )
}

impl<'a> Palette<'a> {
    pub fn new(pixels: &'a mut [u32], width: i32, height: i32) -> Self {
        debug_assert_eq!(pixels.len(), width as usize * height as usize);
        Self {
            pixels,
            bounds: Area::new(0, 0, width, height),
            damage: super::graphics::Damage::new(Area::new(0, 0, width, height)),
            lenses: None,
            previous_hover: None,
            light: None,
            retain_hint: false,
            glyphs: None,
            labels: Vec::new(),
        }
    }
    fn index(&self, x: i32, y: i32) -> usize {
        (y * self.bounds.width + x) as usize
    }
    // Release the mutable pixel slice before GDI writes into the same DIB.
    pub(super) fn into_labels(self) -> (Vec<Label>, super::graphics::Damage) {
        (self.labels, self.damage)
    }
    pub(super) fn gradient(&mut self, area: Area, sample: impl Fn(i32, i32) -> (u32, f32)) {
        let Some(area) = area.intersection(self.bounds) else {
            return;
        };
        self.damage.add(area);
        for y in area.y..area.bottom() {
            for x in area.x..area.right() {
                let (color, coverage) = sample(x, y);
                if coverage > 0. {
                    let i = self.index(x, y);
                    self.pixels[i] = mix(self.pixels[i], color, (coverage.min(1.) * 256.) as u32);
                }
            }
        }
    }
    fn get(&self, p: Point) -> u32 {
        let p = self.bounds.clamp(p);
        self.pixels[self.index(p.0, p.1)] | 0xff000000
    }
    pub fn rect(&mut self, r: Area, c: u32, amount: u32) {
        let Some(r) = r.intersection(self.bounds) else {
            return;
        };
        self.damage.add(r);
        for y in r.y..r.bottom() {
            let i = self.index(r.x, y);
            let row = &mut self.pixels[i..i + r.width as usize];
            if amount == 256 {
                row.fill(c | 0xff000000)
            } else {
                for v in row {
                    *v = mix(*v, c, amount)
                }
            }
        }
    }
    pub fn border(&mut self, r: Area, w: i32, c: u32) {
        self.rect(Area::new(r.x, r.y, r.width, w), c, 256);
        self.rect(Area::new(r.x, r.bottom() - w, r.width, w), c, 256);
        self.rect(Area::new(r.x, r.y, w, r.height), c, 256);
        self.rect(Area::new(r.right() - w, r.y, w, r.height), c, 256);
    }

    pub fn rounded(&mut self, r: Area, radius: i32, c: u32, amount: u32) {
        let Some(clipped) = r.intersection(self.bounds) else {
            return;
        };
        self.damage.add(clipped);
        for y in clipped.y..clipped.bottom() {
            let (left, right) = interior(r, radius, y, clipped);
            let i = self.index(left, y);
            let inner = &mut self.pixels[i..i + (right - left) as usize];
            if amount == 256 {
                inner.fill(c | 0xff00_0000)
            } else {
                for v in inner {
                    *v = mix(*v, c, amount);
                }
            }
            for x in (clipped.x..left).chain(right..clipped.right()) {
                let d = distance(r, x, y, radius);
                if d > -0.5 {
                    let i = self.index(x, y);
                    let coverage = (d + 0.5).min(1.);
                    self.pixels[i] = mix(self.pixels[i], c, (coverage * amount as f32) as u32)
                }
            }
        }
    }
    pub fn dot(&mut self, p: Point, size: i32, c: u32) {
        let d = size.max(2);
        self.rounded(
            Area::new(p.0 - d / 2, p.1 - d / 2, d, d),
            (d + 1) / 2,
            c,
            256,
        )
    }
    pub fn label(&mut self, area: Area, text: impl Into<String>, size: i32, color: u32) {
        self.labels.push(Label {
            area,
            text: text.into(),
            size,
            color,
            left: false,
        })
    }
    pub(super) fn icon(&mut self, icon: Icon, center: Point, size: i32, ink: u32, tone: u32) {
        let left = center.0 - size / 2;
        let top = center.1 - size / 2;
        self.damage.add(Area::new(left, top, size, size));
        let one;
        let glyph = if let Some(cache) = self.glyphs.as_mut() {
            let idx = cache
                .iter()
                .position(|g| g.icon == icon && g.size == size)
                .unwrap_or_else(|| {
                    cache.push(Glyph::new(icon, size));
                    cache.len() - 1
                });
            &cache[idx]
        } else {
            one = Glyph::new(icon, size);
            &one
        };
        for &[x, y, opacity, detail] in &glyph.samples {
            let p = Point(left + i32::from(x), top + i32::from(y));
            if self.bounds.contains(p) {
                let index = (p.1 * self.bounds.width + p.0) as usize;
                self.pixels[index] = mix(
                    self.pixels[index],
                    mix(ink, tone, detail.into()),
                    opacity.into(),
                );
            }
        }
    }
}

// Only colour-independent coverage is reusable. Theme, disabled and active
// ink colours are always applied at draw time. Lifetime is one capture.
pub(super) struct Glyph {
    icon: Icon,
    size: i32,
    samples: Vec<[u16; 4]>,
}

impl Glyph {
    fn new(icon: Icon, size: i32) -> Self {
        const SIDE: i32 = 72;
        const LEN: usize = (SIDE * SIDE * 2) as usize;
        let mask = &icon_masks()[icon as usize * LEN..][..LEN];
        let mut coverage = Vec::new();
        let samples = if size <= 24 { 3 } else { 2 };
        let den = size * samples * 2;
        for y in 0..size {
            for x in 0..size {
                let (mut r, mut g) = (0, 0);
                for sy in 0..samples {
                    let iy = ((y * samples + sy) * 2 + 1) * SIDE / den;
                    for sx in 0..samples {
                        let ix = ((x * samples + sx) * 2 + 1) * SIDE / den;
                        let offset = (2 * (iy * SIDE + ix)) as usize;
                        r += mask[offset] as u32;
                        g += mask[offset + 1] as u32;
                    }
                }
                if r + g == 0 {
                    continue;
                }
                let opacity = ((r + g) / (samples * samples) as u32).min(256);
                coverage.push([
                    x as u16,
                    y as u16,
                    opacity as u16,
                    (g * 256 / (r + g)) as u16,
                ]);
            }
        }
        Self {
            icon,
            size,
            samples: coverage,
        }
    }
}

// A scanline only needs distance tests at the two curved ends.
fn interior(rect: Area, radius: i32, y: i32, clip: Area) -> (i32, i32) {
    if !(rect.y..rect.bottom()).contains(&y) {
        return (clip.x, clip.x);
    }
    let inset = if (rect.y + radius..rect.bottom() - radius).contains(&y) {
        0
    } else {
        radius
    };
    let start = (rect.x + inset).clamp(clip.x, clip.right());
    (start, (rect.right() - inset).clamp(start, clip.right()))
}

/// Signed distance to a rounded rectangle, positive inside, measured at pixel centres.
fn distance(rect: Area, x: i32, y: i32, radius: i32) -> f32 {
    let r = radius.min((rect.height.min(rect.width) + 1) / 2) as f32;
    let dx = (x - rect.x).min(rect.right() - 1 - x) as f32 + 0.5;
    let dy = (y - rect.y).min(rect.bottom() - 1 - y) as f32 + 0.5;
    if dx >= r || dy >= r {
        dx.min(dy)
    } else {
        r - ((r - dx) * (r - dx) + (r - dy) * (r - dy)).sqrt()
    }
}
