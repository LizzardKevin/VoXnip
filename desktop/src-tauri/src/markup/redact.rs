//! Destructive pixel replacement. Sampling reads the composited selection as
//! it stands at this exact layer, never the original screen or hidden pixels.
use super::{mix, Canvas, Mark, Rect, Tool};

impl Canvas<'_> {
    pub(super) fn index(&self, x: i32, y: i32) -> usize {
        (y - self.view.y) as usize * self.view.w as usize + (x - self.view.x) as usize
    }

    pub(super) fn redact(&mut self, m: &Mark) -> Option<()> {
        let path = m.outline()?;
        let Some(area) = self.view.intersect(Rect::enclosing(&path)) else {
            return Some(());
        };
        let mask = if m.points.is_empty() {
            None
        } else {
            Some(area.mask(&path)?)
        };
        let grid = (m.tool != Tool::Cover)
            .then(|| Grid::sample(self, area, m.style.width, m.tool == Tool::Blur));
        if let (Some(grid), None) = (&grid, &mask) {
            grid.fill(self, area);
            return Some(());
        }
        for y in area.y..area.bottom() {
            let start = self.index(area.x, y);
            let row = &mut self.pixels[start..start + area.w as usize];
            let offset = (y - area.y) as usize * row.len();
            for (i, pixel) in row.iter_mut().enumerate() {
                // Even partially covered boundary pixels are fully replaced.
                if mask.as_ref().is_some_and(|a| a.data()[offset + i] == 0) {
                    continue;
                }
                *pixel = match &grid {
                    None => m.style.color | 0xff00_0000,
                    Some(grid) => grid.color(area.x + i as i32, y),
                };
            }
        }
        Some(())
    }

    fn mean(&self, x: i32, y: i32, step: i32) -> u32 {
        // At a clipped screen edge slide the sample inward instead of making
        // the last tile as small as one unmodified source pixel.
        let w = step.min(self.view.w);
        let h = step.min(self.view.h);
        let x = x.clamp(self.view.x, self.view.right() - w);
        let y = y.clamp(self.view.y, self.view.bottom() - h);
        let (mut r, mut g, mut b) = (0, 0, 0);
        for yy in y..y + h {
            let start = self.index(x, yy);
            for &pixel in &self.pixels[start..start + w as usize] {
                r += (pixel >> 16) & 255;
                g += (pixel >> 8) & 255;
                b += pixel & 255;
            }
        }
        let n = (w * h) as u32;
        let avg = |sum: u32| (sum + n / 2) / n;
        0xff00_0000 | (avg(r) << 16) | (avg(g) << 8) | avg(b)
    }
}

struct Grid {
    x: i32,
    y: i32,
    step: i32,
    cols: usize,
    blur: bool,
    colors: Vec<u32>,
}

impl Grid {
    fn sample(canvas: &Canvas<'_>, area: Rect, width: i32, blur: bool) -> Self {
        let mut step = width.clamp(6, 64);
        // Use half-sized samples and a separable [1 2 1] kernel for blur.
        // One extra cell for the filter and one for linear interpolation.
        let area = if blur {
            step /= 2;
            area.pad(2 * step)
        } else {
            area
        };
        let align = |value: i32, origin: i32| origin + (value - origin).div_euclid(step) * step;
        let x = align(area.x, canvas.origin.x);
        let y = align(area.y, canvas.origin.y);
        let cols = ((area.right() - x + step - 1) / step) as usize;
        let rows = ((area.bottom() - y + step - 1) / step) as usize;
        let mut colors = Vec::with_capacity(rows * cols);
        for row in 0..rows {
            for col in 0..cols {
                colors.push(canvas.mean(x + col as i32 * step, y + row as i32 * step, step));
            }
        }
        if blur {
            for (len, stride) in [(cols, 1), (rows, cols)] {
                for start in (0..rows * cols / len).map(|i| if stride == 1 { i * cols } else { i })
                {
                    let mut prev = colors[start];
                    for i in 1..len - 1 {
                        let j = start + i * stride;
                        let current = colors[j];
                        colors[j] = mix(current, mix(prev, colors[j + stride], 128), 128);
                        prev = current;
                    }
                }
            }
        }
        let centre = if blur { step / 2 } else { 0 };
        Self {
            x: x + centre,
            y: y + centre,
            step,
            cols,
            blur,
            colors,
        }
    }

    // A rectangular mask touches every pixel. Expand each grid row only
    // once, then reuse the two adjacent rows while interpolating vertically.
    fn fill(&self, canvas: &mut Canvas<'_>, area: Rect) {
        let mut upper = vec![0; area.w as usize];
        let mut lower = vec![0; area.w as usize];
        let columns: Vec<_> = (area.x..area.right())
            .map(|x| {
                let local = x - self.x;
                (
                    (local / self.step) as usize,
                    ((local % self.step) * 256 / self.step) as u32,
                )
            })
            .collect();
        let expand = |row: i32, dst: &mut [u32]| {
            let offset = row as usize * self.cols;
            for (pixel, &(col, weight)) in dst.iter_mut().zip(&columns) {
                let i = offset + col;
                *pixel = if self.blur {
                    mix(self.colors[i], self.colors[i + 1], weight)
                } else {
                    self.colors[i]
                };
            }
        };
        let mut row = (area.y - self.y) / self.step;
        expand(row, &mut upper);
        if self.blur {
            expand(row + 1, &mut lower);
        }
        for y in area.y..area.bottom() {
            let dy = y - self.y;
            if dy / self.step != row {
                row += 1;
                if self.blur {
                    std::mem::swap(&mut upper, &mut lower);
                    expand(row + 1, &mut lower);
                } else {
                    expand(row, &mut upper);
                }
            }
            let start = canvas.index(area.x, y);
            let dest = &mut canvas.pixels[start..start + upper.len()];
            if !self.blur {
                dest.copy_from_slice(&upper);
                continue;
            }
            let weight = ((dy % self.step) * 256 / self.step) as u32;
            for ((out, &a), &b) in dest.iter_mut().zip(&upper).zip(&lower) {
                *out = mix(a, b, weight);
            }
        }
    }

    fn color(&self, x: i32, y: i32) -> u32 {
        let (x, y) = (x - self.x, y - self.y);
        let s = self.step;
        if !self.blur {
            return self.colors[(y / s) as usize * self.cols + (x / s) as usize];
        }
        let i = (y / s) as usize * self.cols + (x / s) as usize;
        let horizontal = |j: usize| {
            mix(
                self.colors[j],
                self.colors[j + 1],
                ((x % s) * 256 / s) as u32,
            )
        };
        mix(
            horizontal(i),
            horizontal(i + self.cols),
            ((y % s) * 256 / s) as u32,
        )
    }
}
