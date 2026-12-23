use super::{mix, rgb, Rgb};

pub(super) struct Sampler {
    data: Vec<Rgb>,
    width: usize,
    height: usize,
}

impl Sampler {
    pub(super) fn new(
        pixels: &[u32],
        stride: usize,
        width: usize,
        height: usize,
        sigma: f32,
    ) -> Self {
        let mut data = Vec::with_capacity(width * height);
        for row in pixels.chunks(stride).take(height) {
            data.extend(row[..width].iter().copied().map(rgb));
        }

        if sigma > 0.0 {
            // Both axes share one symmetric Gaussian, truncated at four sigma.
            let radius = (4.0 * sigma).ceil() as usize;
            let mut weights: Vec<_> = (0..=radius)
                .map(|i| (-0.5 * (i as f32 / sigma).powi(2)).exp())
                .collect();
            let total = 1.0 + 2.0 * weights[1..].iter().sum::<f32>();
            for weight in &mut weights {
                *weight /= total;
            }
            let mut temp = vec![[0.0; 3]; data.len()];
            blur_transpose(&data, &mut temp, width, &weights);
            blur_transpose(&temp, &mut data, height, &weights);
        }

        Self {
            data,
            width,
            height,
        }
    }

    pub(super) fn at(&self, x: f32, y: f32) -> Rgb {
        let x = x.clamp(0.0, (self.width - 1) as f32);
        let y = y.clamp(0.0, (self.height - 1) as f32);
        let left = x as usize;
        let right = (left + 1).min(self.width - 1);
        let top = y as usize;
        let bottom = (top + 1).min(self.height - 1);
        let row = |j: usize| {
            let start = j * self.width;
            mix(self.data[start + left], self.data[start + right], x.fract())
        };
        mix(row(top), row(bottom), y.fract())
    }
}

fn blur_transpose(src: &[Rgb], dst: &mut [Rgb], width: usize, weights: &[f32]) {
    let height = src.len() / width;
    for (y, row) in src.chunks_exact(width).enumerate() {
        for (x, center) in row.iter().enumerate() {
            let mut sum = center.map(|v| v * weights[0]);
            for (d, &weight) in weights.iter().enumerate().skip(1) {
                let a = row[x.saturating_sub(d)];
                let b = row[(x + d).min(width - 1)];
                for i in 0..3 {
                    sum[i] += (a[i] + b[i]) * weight;
                }
            }
            dst[x * height + y] = sum.map(|v| v.min(1.0));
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
