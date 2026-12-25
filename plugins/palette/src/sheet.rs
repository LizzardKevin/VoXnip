use crate::{lettering::Font, rgb::Image};

type Color = [u8; 3];
const BG: Color = [241, 243, 246];

fn canvas(width: usize, height: usize) -> Image {
    Image {
        width,
        height,
        pixels: vec![BG; width * height],
    }
}
fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0., 1.);
    std::array::from_fn(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t).round() as u8)
}

fn ramp(colors: &[Color], x: f32) -> Color {
    let t = x.clamp(0., 1.) * (colors.len() - 1) as f32;
    let i = (t as usize).min(colors.len() - 2);
    mix(colors[i], colors[i + 1], t - i as f32)
}

// Distance in physical pixels for antialiased corners and a fine inset keyline.
// Solid samples are completely flat away from the perimeter.
fn rounded(
    out: &mut Image,
    [x, y, w, h]: [usize; 4],
    radius: f32,
    fill: impl Fn(usize, usize) -> Color,
) {
    for j in 0..h {
        let dy = radius - (j.min(h - 1 - j) as f32 + 0.5);
        let start = (y + j) * out.width + x;
        for (i, pixel) in out.pixels[start..start + w].iter_mut().enumerate() {
            let dx = radius - (i.min(w - 1 - i) as f32 + 0.5);
            let d = if dx > 0. && dy > 0. {
                radius - (dx * dx + dy * dy).sqrt()
            } else {
                radius - dx.max(dy)
            };
            if d <= -0.5 {
                continue;
            }
            let mut col = fill(i, j);
            if d < 2. {
                col = mix(col, [27, 38, 51], 0.11 * (2. - d).min(1.));
            }
            *pixel = mix(*pixel, col, d + 0.5);
        }
    }
}

fn strip(colors: &[Color]) -> Option<Image> {
    const W: usize = 1680;
    const H: usize = 492;
    let mut out = canvas(1800, 1080);
    // The upper field spreads each colour into its neighbours. The narrow
    // ramp below is linear and the swatches are the authoritative samples.
    rounded(&mut out, [60, 60, W, H], 46., |i, j| {
        let x = (i as f32 + 0.5) / W as f32;
        let y = (j as f32 + 0.5) / H as f32;
        let center =
            x + 0.09 * (2.0 * y - 1.) * ((x * 6.4 + 0.4).cos()) + 0.045 * ((y - 0.5) * 4.2).sin();
        let blur = 0.12 + 0.09 * y;
        let mut sum = [0u32; 3];
        for n in -5i32..=5 {
            let c = ramp(colors, center + blur * n as f32 / 5.);
            for (s, v) in sum.iter_mut().zip(c) {
                *s += v as u32 * (6 - n.unsigned_abs());
            }
        }
        let c = sum.map(|v| ((v + 18) / 36) as u8);
        let light = (1. - y) * 0.13 + (1. - (x - 0.42).abs() * 2.).max(0.) * 0.07;
        mix(c, [255; 3], light)
    });
    rounded(&mut out, [60, 580, W, 82], 41., |i, _| {
        ramp(colors, i as f32 / (W - 1) as f32)
    });
    let width = W / colors.len();
    rounded(&mut out, [60, 690, W, 330], 42., |i, _| colors[i / width]);
    let mut font = Font::new(42)?;
    for (i, c) in colors.iter().enumerate() {
        font.label(&mut out, *c, 60 + width * i + width / 2, 944, false)?;
    }
    Some(out)
}

fn pills(colors: &[Color]) -> Option<Image> {
    let mut out = canvas(1080, 144 + colors.len() * 196 - 22);
    let mut font = Font::new(60)?;
    for (idx, &c) in colors.iter().enumerate() {
        let y = 72 + idx * 196;
        rounded(&mut out, [72, y, 724, 174], 87., |_, _| c);
        font.label(&mut out, c, 728, y + 87, true)?;
        let prev = colors[idx.saturating_sub(1)];
        let next = colors[(idx + 1).min(colors.len() - 1)];
        rounded(&mut out, [834, y, 174, 174], 87., |i, j| {
            let u = (i as f32 - 86.5) / 87.;
            let v = (j as f32 - 86.5) / 87.;
            let t = (u * 0.57 + v * 0.78 + 0.08 * (v * v - u * u)).clamp(-1., 1.);
            let blend = if t < 0. {
                mix(c, prev, -t)
            } else {
                mix(c, next, t)
            };
            let rim = ((u * u + v * v - 0.84) * 6.25).clamp(0., 1.);
            let light = (0.5 - 0.32 * u - 0.48 * v).clamp(0., 1.);
            mix(blend, [255; 3], light * (0.16 + 0.35 * rim))
        });
    }
    Some(out)
}

pub fn render(colors: &[Color], vertical: bool) -> Option<Image> {
    if !(5..=7).contains(&colors.len()) {
        return None;
    }
    if vertical {
        pills(colors)
    } else {
        strip(colors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn labels_have_ink_and_swatches_match_their_sample() {
        let colors = [
            [0, 0, 0],
            [255, 255, 255],
            [200, 79, 0],
            [4, 88, 221],
            [210, 192, 9],
            [14, 32, 44],
            [84, 203, 81],
        ];
        for n in 5..=7 {
            for vertical in [false, true] {
                let img = render(&colors[..n], vertical).unwrap();
                for (i, &c) in colors[..n].iter().enumerate() {
                    let (x, y, tx, ty) = if vertical {
                        (180, 159 + i * 196, 552, 159 + i * 196)
                    } else {
                        let x = 60 + 1680 / n * i + 840 / n;
                        (x, 790, x, 944)
                    };
                    assert_eq!(img.pixels[y * img.width + x], c);
                    let pixels = (ty - 30..ty + 30).flat_map(|y| {
                        &img.pixels[y * img.width + tx - 93..y * img.width + tx + 93]
                    });
                    assert!(pixels.filter(|&&p| p != c).count() > 400);
                }
            }
        }
    }
}
