//! Liquid Glass for native controls. Input is a disposable, already composed
//! preview (0xAARRGGBB). There is deliberately no handle to a capture or Doc.
//! Optical model after M1 material.js and the pinned Liquid Glass engine.ts.
mod sampler;
#[cfg(test)]
mod tests;
use crate::markup::Rect;
use sampler::Sampler;

type Rgb = [f32; 3];

#[derive(Clone, Copy, PartialEq)]
pub enum Finish {
    Panel,
    Hover,
    Accent(u32),
}

pub struct Glass {
    pub scale: f32,
    pub dark: bool,
}

pub(crate) fn gaussian(sigma: f32) -> Vec<f32> {
    let radius = (4.0 * sigma).ceil() as usize;
    let mut weights = vec![1.];
    weights.extend((1..=radius).map(|i| (-0.5 * (i as f32 / sigma).powi(2)).exp()));
    let total = 1.0 + 2.0 * weights[1..].iter().sum::<f32>();
    for weight in &mut weights {
        *weight /= total;
    }
    weights
}

fn rgb(pixel: u32) -> Rgb {
    let [_, r, g, b] = pixel.to_be_bytes();
    [
        r as f32 * (1. / 255.),
        g as f32 * (1. / 255.),
        b as f32 * (1. / 255.),
    ]
}
fn mix(a: Rgb, b: Rgb, f: f32) -> Rgb {
    [
        a[0] + (b[0] - a[0]) * f,
        a[1] + (b[1] - a[1]) * f,
        a[2] + (b[2] - a[2]) * f,
    ]
}
fn ramp(x: f32) -> f32 {
    let k = x.clamp(0., 1.);
    k * k * (3. - 2. * k)
}

// Signed distance from a rounded rectangle (positive inside) and its outward
// normal. Straight edges have a normal too, including the ends of a capsule.
fn bevel(x: f32, y: f32, w: f32, h: f32, radius: f32) -> (f32, f32, f32) {
    let u = x.abs() - w + radius;
    let v = y.abs() - h + radius;
    let dx = u.max(0.);
    let dy = v.max(0.);
    let len = (dx * dx + dy * dy).sqrt();
    let edge = radius - len - u.max(v).min(0.);
    if len > 0. {
        (edge, x.signum() * dx / len, y.signum() * dy / len)
    } else if u > v {
        (edge, x.signum(), 0.)
    } else {
        (edge, 0., y.signum())
    }
}

impl Glass {
    pub(crate) fn sigmas(&self, panel: bool) -> [f32; 2] {
        [
            self.scale * if panel { 1.75 } else { 0.62 },
            self.scale * 0.42,
        ]
    }

    /// Coordinates and radius are physical pixels in the preview. Only the
    /// lens' bounding box is touched, including for partly clipped toolbars.
    pub fn paint(
        &self,
        pixels: &mut [u32],
        stride: usize,
        rect: Rect,
        radius: f32,
        finish: Finish,
    ) {
        let Rect { x, y, w, h } = rect;
        let left = x.max(0);
        let top = y.max(0);
        let right = (x + w).min(stride as i32);
        let bottom = (y + h).min((pixels.len() / stride) as i32);
        if left >= right || top >= bottom {
            return;
        }
        let half_w = w as f32 * 0.5;
        let half_h = h as f32 * 0.5;
        let r = radius.min(half_w).min(half_h);
        let scale = self.scale;
        let is_panel = matches!(finish, Finish::Panel);
        let width = r.min(if is_panel { 12. } else { 6. } * scale).max(1.);
        let depth = r.min(25. * scale) * if is_panel { 1. } else { 0.55 };
        let sheen = if matches!(finish, Finish::Accent(_)) {
            0.05
        } else {
            0.022
        };
        let source = &pixels[top as usize * stride + left as usize..];
        let [soft, sharp] = Sampler::pair(
            source,
            stride,
            (right - left) as usize,
            (bottom - top) as usize,
            self.sigmas(is_panel),
        );

        // Across the flat part of the lens, every pixel of a scanline
        // has the same normal, light, dispersion and vertical refraction.
        let profile = |dist: f32, nx: f32, ny: f32, py: f32| {
            let top_light = sheen * (1. - py / half_h) * 0.5;
            let d = dist / scale * if is_panel { 1. } else { 1.38 };
            if dist >= width && d >= 12. {
                return (0., 0., 1., [top_light; 3]);
            }
            let curve = 1. - ramp(dist / width);
            let pull = if curve > 0. {
                depth * curve.powf(1.6)
            } else {
                0.
            };
            let light = -nx * 0.52 - ny * 0.854;
            let spec = light.abs().powi(5);
            let rim = (-((d - 0.59) / 0.64).powi(2)).exp();
            let reflection = rim * (0.16 + 0.47 * spec + 0.24 * light.max(0.))
                + curve * (0.017 + 0.125 * spec + 0.053 * light.max(0.));
            let strength = if is_panel { 1. } else { 0.60 };
            let reflection = (reflection * strength).min(1.);
            let shade = 1. - 0.115 * (-((d - 2.1) / 1.35).powi(2)).exp() * strength;
            let bounce = if light < 0. {
                (-((d - 3.7) / 1.8).powi(2)).exp() * (-light) * strength
            } else {
                0.
            };
            let bias = [
                0.950 * reflection * shade + top_light + 0.088 * bounce,
                0.985 * reflection * shade + top_light + 0.081 * bounce,
                reflection * shade + top_light + 0.072 * bounce,
            ];
            (curve, pull, (1. - reflection) * shade, bias)
        };
        let pack = |color: Rgb| {
            let norm = |v: f32| (v * 255. + 0.5) as u8;
            let [red, green, blue] = [norm(color[0]), norm(color[1]), norm(color[2])];
            u32::from_be_bytes([255, red, green, blue])
        };
        for j in top..bottom {
            let py = (j - y) as f32 + 0.5 - half_h;
            let dist = half_h - py.abs();
            let border = dist.max(r).ceil() as i32;
            let start = (x + border).clamp(left, right);
            let end = (x + w - border).clamp(start, right);
            let row = &mut pixels[j as usize * stride..][..stride];
            if start < end {
                let ny = py.signum();
                let (curve, pull, mult, bias) = profile(dist, 0., ny, py);
                let v = (j - top) as f32 - py * 0.022 - ny * pull;
                let split = ny * pull * 0.039;
                let background = soft.line(v);
                let edge = [sharp.line(v - split), sharp.line(v), sharp.line(v + split)];
                for i in start..end {
                    let px = (i - x) as f32 + 0.5 - half_w;
                    let u = (i - left) as f32 - px * 0.022;
                    let mut seen = background.at(u);
                    if curve > 0. {
                        let fine = [
                            edge[0].channel(u, 0),
                            edge[1].channel(u, 1),
                            edge[2].channel(u, 2),
                        ];
                        seen = mix(seen, fine, curve);
                    }
                    let [r, g, b] = self.tint(seen, curve, finish);
                    row[i as usize] =
                        pack([r * mult + bias[0], g * mult + bias[1], b * mult + bias[2]]);
                }
            }
            for i in (left..start).chain(end..right) {
                let px = (i - x) as f32 + 0.5 - half_w;
                let (dist, nx, ny) = bevel(px, py, half_w, half_h, r);
                if dist <= -0.5 {
                    continue;
                }
                let (curve, pull, mult, bias) = profile(dist, nx, ny, py);
                let u = (i - left) as f32 - px * 0.022 - nx * pull;
                let v = (j - top) as f32 - py * 0.022 - ny * pull;
                let mut seen = soft.at(u, v);
                if curve > 0. {
                    let split = pull * 0.039;
                    let edge = [
                        sharp.line(v - ny * split).channel(u - nx * split, 0),
                        sharp.line(v).channel(u, 1),
                        sharp.line(v + ny * split).channel(u + nx * split, 2),
                    ];
                    seen = mix(seen, edge, curve);
                }
                let base = self.tint(seen, curve, finish);
                let color = [
                    base[0] * mult + bias[0],
                    base[1] * mult + bias[1],
                    base[2] * mult + bias[2],
                ];
                let target = &mut row[i as usize];
                *target = if dist >= 0.5 {
                    pack(color)
                } else {
                    pack(mix(rgb(*target), color, dist + 0.5))
                };
            }
        }
    }

    #[inline(always)]
    fn tint(&self, seen: Rgb, curve: f32, finish: Finish) -> Rgb {
        match finish {
            Finish::Accent(accent) => mix(rgb(accent), seen, 0.18 + 0.15 * curve),
            Finish::Hover => mix(
                seen,
                if self.dark {
                    [0.36, 0.42, 0.50]
                } else {
                    [0.12, 0.17, 0.24]
                },
                if self.dark { 0.14 } else { 0.06 },
            ),
            Finish::Panel => {
                let luma = seen[0] * 0.2126 + seen[1] * 0.7152 + seen[2] * 0.0722;
                let scene = mix([luma; 3], seen, 1.44);
                // Compress bright and saturated fields under white lettering. Let the
                // rim carry the source colour without overshooting on near-black.
                if self.dark {
                    let [r, g, b] = scene;
                    let energy = 0.2126 * r * r + 0.7152 * g * g + 0.0722 * b * b;
                    let transmission = 0.98 / (1. + 7.45 * energy).sqrt();
                    mix(
                        [0.065, 0.09, 0.126],
                        scene,
                        transmission + (1. - transmission) * 0.77 * curve,
                    )
                } else {
                    mix(
                        [0.97, 0.982, 1.],
                        scene,
                        0.414 + 0.21 * luma + 0.367 * curve,
                    )
                }
            }
        }
    }
}
