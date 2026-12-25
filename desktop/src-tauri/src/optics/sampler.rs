use super::Rgb;

// Four contiguous lanes let the compiler accumulate a whole pixel at once.
// The preview is opaque, so the fourth lane has no optical meaning.
type Pixel = [f32; 4];

pub(super) struct Sampler {
    data: Vec<Pixel>,
    width: usize,
    height: usize,
}

impl Sampler {
    pub(super) fn pair(
        pixels: &[u32],
        stride: usize,
        width: usize,
        height: usize,
        sigmas: [f32; 2],
    ) -> [Self; 2] {
        let mut data = Vec::with_capacity(width * height);
        for row in pixels.chunks(stride).take(height) {
            data.extend(row[..width].iter().map(|&p| {
                let channel = |v: u32| (v & 255) as f32 * (1. / 255.);
                [channel(p >> 16), channel(p >> 8), channel(p), 0.]
            }));
        }

        // Share the horizontal scratch and recycle the unfiltered pixels
        // for the sharp result once its horizontal pass has consumed them.
        let weights = sigmas.map(super::gaussian);
        let mut temp = vec![[0.; 4]; data.len()];
        let mut soft = vec![[0.; 4]; data.len()];
        blur(&data, &mut temp, width, &weights[0], true);
        blur(&temp, &mut soft, width, &weights[0], false);
        blur(&data, &mut temp, width, &weights[1], true);
        blur(&temp, &mut data, width, &weights[1], false);
        [soft, data].map(|data| Self {
            data,
            width,
            height,
        })
    }

    #[cfg(test)]
    fn new(pixels: &[u32], stride: usize, width: usize, height: usize, sigma: f32) -> Self {
        let [sampler, _] = Self::pair(pixels, stride, width, height, [sigma, 0.]);
        sampler
    }

    pub(super) fn line(&self, y: f32) -> Line<'_> {
        let y = y.clamp(0.0, (self.height - 1) as f32);
        let top = y as usize;
        let bottom = (top + 1).min(self.height - 1);
        let row = |j| &self.data[j * self.width..][..self.width];
        Line {
            a: row(top),
            b: row(bottom),
            fraction: y - top as f32,
        }
    }

    pub(super) fn at(&self, x: f32, y: f32) -> Rgb {
        self.line(y).at(x)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Line<'a> {
    a: &'a [Pixel],
    b: &'a [Pixel],
    fraction: f32,
}

impl Line<'_> {
    #[inline]
    pub(super) fn channel(self, x: f32, c: usize) -> f32 {
        let x = x.clamp(0., (self.a.len() - 1) as f32);
        let left = x as usize;
        let right = (left + 1).min(self.a.len() - 1);
        let f = x - left as f32;
        let mix = |row: &[Pixel]| row[left][c] + (row[right][c] - row[left][c]) * f;
        let a = mix(self.a);
        a + (mix(self.b) - a) * self.fraction
    }

    pub(super) fn at(self, x: f32) -> Rgb {
        #[cfg(not(target_arch = "x86_64"))]
        {
            [self.channel(x, 0), self.channel(x, 1), self.channel(x, 2)]
        }
        // A Pixel has exactly four f32 lanes. x64 guarantees SSE2.
        #[cfg(target_arch = "x86_64")]
        unsafe {
            use std::arch::x86_64::*;
            let x = x.clamp(0., (self.a.len() - 1) as f32);
            let left = x as usize;
            let right = (left + 1).min(self.a.len() - 1);
            let pixel = |r: &[Pixel], idx: usize| _mm_loadu_ps(r[idx].as_ptr());
            let mix = |a: __m128, b: __m128, f| {
                _mm_add_ps(a, _mm_mul_ps(_mm_sub_ps(b, a), _mm_set1_ps(f)))
            };
            let r = |r: &[Pixel]| mix(pixel(r, left), pixel(r, right), x - left as f32);
            let mut out = [0.; 4];
            _mm_storeu_ps(out.as_mut_ptr(), mix(r(self.a), r(self.b), self.fraction));
            [out[0], out[1], out[2]]
        }
    }
}

fn blur(src: &[Pixel], dst: &mut [Pixel], width: usize, weights: &[f32], horizontal: bool) {
    let height = src.len() / width;
    let radius = weights.len() - 1;
    let mut padded = vec![[0.; 4]; if horizontal { width + radius * 2 } else { 0 }];
    for (y, row) in src.chunks_exact(width).enumerate() {
        let pixels = &mut dst[y * width..][..width];
        for (out, center) in pixels.iter_mut().zip(row) {
            #[cfg(not(target_arch = "x86_64"))]
            {
                *out = center.map(|v| v * weights[0]);
            }
            #[cfg(target_arch = "x86_64")]
            unsafe {
                use std::arch::x86_64::*;
                _mm_storeu_ps(
                    out.as_mut_ptr(),
                    _mm_mul_ps(_mm_loadu_ps(center.as_ptr()), _mm_set1_ps(weights[0])),
                );
            }
        }
        if horizontal {
            padded[..radius].fill(row[0]);
            padded[radius..][..width].copy_from_slice(row);
            padded[radius + width..].fill(row[width - 1]);
        }
        for (d, &weight) in weights.iter().enumerate().skip(1) {
            let (lo, hi) = if horizontal {
                (&padded[radius - d..], &padded[radius + d..])
            } else {
                (
                    &src[y.saturating_sub(d) * width..],
                    &src[(y + d).min(height - 1) * width..],
                )
            };
            for ((out, a), b) in pixels.iter_mut().zip(lo).zip(hi) {
                // SSE2 is part of the x64 ABI. Each slice element has four
                // floats; loadu/storeu make no additional alignment assumptions.
                #[cfg(target_arch = "x86_64")]
                unsafe {
                    use std::arch::x86_64::*;
                    let pair = _mm_add_ps(_mm_loadu_ps(a.as_ptr()), _mm_loadu_ps(b.as_ptr()));
                    let sum = _mm_add_ps(
                        _mm_loadu_ps(out.as_ptr()),
                        _mm_mul_ps(pair, _mm_set1_ps(weight)),
                    );
                    _mm_storeu_ps(out.as_mut_ptr(), sum);
                }
                #[cfg(not(target_arch = "x86_64"))]
                for c in 0..4 {
                    out[c] += (a[c] + b[c]) * weight;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(actual: Rgb, expected: Rgb) {
        for i in 0..3 {
            assert!(
                (actual[i] - expected[i]).abs() < 1e-6,
                "{actual:?} != {expected:?}"
            );
        }
    }

    #[test]
    fn flat_color_survives_wide_blur_and_row_padding() {
        let pixels = [0xffff0080, 0x00ff0080, 0xff00ff00, 0x80ff0080, 0xffff0080];
        let sampler = Sampler::new(&pixels, 3, 2, 2, 8.5);
        for (x, y) in [(-9.0, -9.0), (0.25, 0.75), (9.0, 9.0)] {
            close(sampler.at(x, y), [1.0, 0.0, 128.0 / 255.0]);
        }
    }

    #[test]
    fn pixel_centers_interpolate_and_extend_at_edges() {
        let sampler = Sampler::new(&[0xff0000, 0x00ff00, 0x0000ff, 0], 2, 2, 2, 0.0);
        close(sampler.at(0.0, 0.0), [1.0, 0.0, 0.0]);
        close(sampler.at(1.0, 0.0), [0.0, 1.0, 0.0]);
        close(sampler.at(0.25, 0.5), [0.375, 0.125, 0.375]);
        close(sampler.at(-1.0, 0.5), [0.5, 0.0, 0.5]);
        close(sampler.at(0.5, 8.0), [0.0, 0.0, 0.5]);
    }

    #[test]
    fn both_layers_match_the_scalar_gaussian_at_odd_strides_and_clipped_edges() {
        let source = (0..9 * 5)
            .map(|i: u32| i.wrapping_mul(0x217a3b))
            .collect::<Vec<_>>();
        for scale in [1., 1.25, 1.5, 2.] {
            let sigmas = [scale * 1.75, scale * 0.42];
            let layers = Sampler::pair(&source, 9, 7, 5, sigmas);
            for (layer, sigma) in layers.iter().zip(sigmas) {
                let radius = (4. * sigma).ceil() as i32;
                for (x, y) in [(0, 0), (1, 4), (3, 1), (6, 4)] {
                    let mut total = 0.;
                    let mut sum = [0f64; 3];
                    for dy in -radius..=radius {
                        for dx in -radius..=radius {
                            let d = (dx * dx + dy * dy) as f64;
                            let weight = (-0.5 * d / f64::from(sigma).powi(2)).exp();
                            let i = (x + dx).clamp(0, 6) + 9 * (y + dy).clamp(0, 4);
                            let pixel = crate::optics::rgb(source[i as usize]);
                            for c in 0..3 {
                                sum[c] += weight * f64::from(pixel[c]);
                            }
                            total += weight;
                        }
                    }
                    close(
                        layer.at(x as f32, y as f32),
                        sum.map(|n| (n / total) as f32),
                    );
                }
            }
        }
    }

    #[test]
    fn impulse_has_equal_falloff_on_both_axes() {
        let mut pixels = [0; 35];
        pixels[17] = 0xff0000;
        let sampler = Sampler::new(&pixels, 7, 7, 5, 1.0);
        let peak = sampler.at(3.0, 2.0)[0];
        assert!((peak - 0.159156).abs() < 1e-6);
        for (x, y) in [(2.0, 2.0), (4.0, 2.0), (3.0, 1.0), (3.0, 3.0)] {
            close(sampler.at(x, y), [peak * (-0.5f32).exp(), 0.0, 0.0]);
        }
    }
}
