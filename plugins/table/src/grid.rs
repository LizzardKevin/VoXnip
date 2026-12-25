use crate::pixels::Image;
use std::ops::Range;

#[derive(Clone, Default)]
pub struct Grid {
    pub rows: Vec<usize>,
    pub columns: Vec<usize>,
}

// A rule contrasts with the paper on both sides for most of its length.
// Check the edge against just the inner side, so tightly cropped grids work.
fn rules(len: usize, span: usize, pixel: impl Fn(usize, usize) -> u8) -> Vec<Range<usize>> {
    const STEP: usize = 4;
    if len < STEP * 2 || span < STEP * 2 {
        return Vec::new();
    }
    let mut lines: Vec<Range<usize>> = vec![];
    for i in 0..len {
        let mut support = 0;
        for j in 0..span {
            let p = pixel(i, j) as i16;
            let l = pixel(i.checked_sub(STEP).unwrap_or(i + STEP), j) as i16 - p;
            let r = pixel(if i + STEP < len { i + STEP } else { i - STEP }, j) as i16 - p;
            if (l.min(r) >= 10) || (l.max(r) <= -10) {
                support += 1;
            }
        }
        if support * 100 >= span * 55 {
            if let Some(line) = lines.last_mut().filter(|line| line.end == i) {
                line.end = i + 1;
            } else {
                lines.push(i..i + 1);
            }
        }
    }
    lines.retain(|line| line.len() <= STEP);
    lines
}

impl Grid {
    pub fn detect(image: &mut Image) -> Self {
        let w = image.width;
        let h = image.height;
        let rows = rules(h, w, |i, j| image.gray[i * w + j]);
        let cols = rules(w, h, |i, j| image.gray[j * w + i]);
        let valid = |lines: &[Range<usize>]| {
            lines.len() >= 2
                && lines
                    .windows(2)
                    .all(|pair| pair[1].start >= pair[0].end + 6)
        };
        if !valid(&rows) || !valid(&cols) {
            return Self::default();
        }

        // Erase the rules from the recognition bitmap only. A copied adjacent
        // row or column also follows the fill of a colored header or dark table.
        for line in &rows {
            let src = if line.end == h {
                line.start - 1
            } else {
                line.end
            };
            for y in line.clone() {
                image.gray.copy_within(src * w..(src + 1) * w, y * w);
            }
        }
        for row in image.gray.chunks_exact_mut(w) {
            for line in &cols {
                let src = if line.end == w {
                    line.start - 1
                } else {
                    line.end
                };
                let v = row[src];
                row[line.clone()].fill(v);
            }
        }
        let centers =
            |rules: Vec<Range<usize>>| rules.into_iter().map(|r| (r.start + r.end) / 2).collect();
        Self {
            rows: centers(rows),
            columns: centers(cols),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_only_rules_on_light_dark_and_tightly_cropped_tables() {
        for fill in [248, 20] {
            let mut gray = vec![fill; 121 * 81];
            for (i, p) in gray.iter_mut().enumerate() {
                if i % 121 % 40 == 0 || i / 121 % 20 == 0 {
                    *p = 255 - fill;
                }
            }
            gray[17 * 121 + 50] = 125;
            let mut im = Image {
                width: 121,
                height: 81,
                gray,
            };
            let grid = Grid::detect(&mut im);
            assert_eq!(grid.rows, [0, 20, 40, 60, 80]);
            assert_eq!(grid.columns, [0, 40, 80, 120]);
            assert_eq!(im.gray[17 * 121 + 50], 125);
            assert_eq!(im.gray.iter().filter(|&&v| v != fill).count(), 1);
        }
    }
}
