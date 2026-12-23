//! Liquid Glass for native controls. Input is a disposable, already composed
//! preview (0xAARRGGBB). There is deliberately no handle to a capture or Doc.
//! Optical model after M1 material.js and the pinned Liquid Glass engine.ts.
mod sampler;
#[cfg(test)]
mod tests;
use crate::markup::Rect;
use sampler::Sampler;

type Rgb = [f32; 3];

#[derive(Clone, Copy)]
pub enum Finish {
    Panel,
    Hover,
    Accent(u32),
}

pub struct Glass {
    pub scale: f32,
    pub dark: bool,
}

fn rgb(pixel: u32) -> Rgb {
    let [_, r, g, b] = pixel.to_be_bytes();
    [r, g, b].map(|v| v as f32 / 255.)
}
fn mix(a: Rgb, b: Rgb, f: f32) -> Rgb {
    std::array::from_fn(|c| a[c] + (b[c] - a[c]) * f)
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
        let sample = |sigma| {
            Sampler::new(
                source,
                stride,
                (right - left) as usize,
                (bottom - top) as usize,
                sigma,
            )
        };
        let soft = sample(scale * if is_panel { 2.5 } else { 0.8 });
        let sharp = sample(scale * 0.5);
        for j in top..bottom {
            for i in left..right {
                let px = (i - x) as f32 + 0.5 - half_w;
                let py = (j - y) as f32 + 0.5 - half_h;
                let (dist, nx, ny) = bevel(px, py, half_w, half_h, r);
                if dist <= -0.5 {
                    continue;
                }
                let curve = 1. - ramp(dist / width);
                // Pull the outer rim inward by up to 25 logical pixels. Reveal a finer
                // image, with dispersion confined to the refracted part.
                let pull = depth * curve.powf(1.6);
                let u = (i - left) as f32 - px * 0.022 - nx * pull;
                let v = (j - top) as f32 - py * 0.022 - ny * pull;
                let mut seen = soft.at(u, v);
                if curve > 0. {
                    let split = pull * 0.039;
                    let edge = [
                        sharp.at(u - nx * split, v - ny * split)[0],
                        sharp.at(u, v)[1],
                        sharp.at(u + nx * split, v + ny * split)[2],
                    ];
                    seen = mix(seen, edge, curve);
                }
                let base = self.tint(seen, curve, finish);
                let d = dist / scale * if is_panel { 1. } else { 1.38 };
                let light = -nx * 0.52 - ny * 0.854;
                let spec = light.abs().powi(5);
                let rim = (-((d - 0.67) / 0.68).powi(2)).exp();
                let reflection = rim * (0.25 + 0.48 * spec + 0.15 * light.max(0.))
                    + curve * (0.023 + 0.13 * spec + 0.06 * light.max(0.));
                let strength = if is_panel { 1. } else { 0.60 };
                let mut color = mix(base, [0.95, 0.985, 1.], (reflection * strength).min(1.));
                // A narrow warm return on the lower curve and a shallow
                // inner shade separate a clear rim from a white background.
                let shade = (-((d - 2.1) / 1.35).powi(2)).exp() * strength;
                let top_light = sheen * (1. - py / half_h) * 0.5;
                let bounce = (-((d - 3.7) / 1.8).powi(2)).exp() * (-light).max(0.) * strength;
                for c in 0..3 {
                    color[c] = color[c] * (1. - 0.115 * shade)
                        + top_light
                        + [0.088, 0.081, 0.072][c] * bounce;
                }
                let target = &mut pixels[j as usize * stride + i as usize];
                let aa = mix(rgb(*target), color, (dist + 0.5).min(1.));
                let [red, green, blue] = aa.map(|c| (c * 255. + 0.5) as u8);
                *target = u32::from_be_bytes([255, red, green, blue])
            }
        }
    }

    fn tint(&self, seen: Rgb, curve: f32, finish: Finish) -> Rgb {
        match finish {
            Finish::Accent(accent) => mix(rgb(accent), seen, 0.10 + 0.15 * curve),
            Finish::Hover => mix(
                seen,
                if self.dark {
                    [0.36, 0.42, 0.50]
                } else {
                    [0.12, 0.17, 0.24]
                },
                if self.dark { 0.20 } else { 0.08 },
            ),
            Finish::Panel => {
                let luma = seen[0] * 0.2126 + seen[1] * 0.7152 + seen[2] * 0.0722;
                let scene = mix([luma; 3], seen, 1.36);
                // Compress bright and saturated fields under white lettering. Let the
                // rim carry the source colour without overshooting on near-black.
                if self.dark {
                    let [r, g, b] = scene;
                    let energy = 0.2126 * r * r + 0.7152 * g * g + 0.0722 * b * b;
                    let transmission = 0.94 / (1. + 6.9 * energy).sqrt();
                    mix(
                        [0.065, 0.09, 0.126],
                        scene,
                        transmission + (1. - transmission) * 0.77 * curve,
                    )
                } else {
                    mix([0.97, 0.982, 1.], scene, 0.40 + 0.21 * luma + 0.38 * curve)
                }
            }
        }
    }
}
