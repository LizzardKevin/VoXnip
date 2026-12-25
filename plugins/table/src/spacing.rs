use crate::{grid::Grid, pixels::Image};
use std::ops::Range;

// The system reader tends to skip isolated numbers surrounded by whitespace.
// Compact the ink before recognition and retain every boundary in the new
// coordinates, even if a column or row has no ink at all.
pub fn prepare(mut image: Image, grid: &mut Grid) -> Image {
    let (w, h) = (image.width, image.height);
    let mut ink = vec![false; w];
    let mut lines = vec![false; h];
    for (y, row) in image.gray.chunks_exact_mut(w).enumerate() {
        let mut hist = [0usize; 256];
        for &v in row.iter() {
            hist[v as usize] += 1;
        }
        let paper = hist.iter().enumerate().max_by_key(|&(_, n)| n).unwrap().0 as u8;
        for (x, v) in row.iter_mut().enumerate() {
            *v = 255 - v.abs_diff(paper);
            if *v < 228 {
                ink[x] = true;
                lines[y] = true;
            }
        }
    }
    let mut heights: Vec<_> = lines
        .chunk_by(|a, b| a == b)
        .filter(|l| l[0] && l.len() >= 5)
        .map(|l| l.len())
        .collect();
    let mid = heights.len() / 2;
    if heights.is_empty() {
        return image;
    }
    let line = *heights.select_nth_unstable(mid).1;
    if line > 120 {
        return image;
    }
    // A crop may clip one or both outside rules. Visible text beyond an
    // internal rule must still get its own cell instead of being discarded.
    if !grid.columns.is_empty() {
        extend_edges(&mut grid.columns, &ink);
        extend_edges(&mut grid.rows, &lines);
    }
    let (cols, rows) =
        if grid.columns.is_empty() || (grid.columns.len() == 2 && grid.rows.len() == 2) {
            (bands(&ink, line), bands(&lines, (line / 3).max(3)))
        } else {
            let spans = |v: &[usize]| v.windows(2).map(|p| p[0]..p[1]).collect();
            (spans(&grid.columns), spans(&grid.rows))
        };
    if cols.len() < 2 || rows.is_empty() || rows.len() * cols.len() > 512 * 1024 {
        return image;
    }
    let mut widths = vec![0; cols.len()];
    let mut heights = vec![0; rows.len()];
    let mut cells = Vec::new();
    for (r, ys) in rows.iter().enumerate() {
        for (c, xs) in cols.iter().enumerate() {
            let (mut left, mut right, mut top, mut bottom) = (w, 0, h, 0);
            for y in ys.clone() {
                let row = &image.gray[y * w + xs.start..y * w + xs.end];
                if let Some(x) = row.iter().position(|&p| p < 228) {
                    left = left.min(xs.start + x);
                    right = right.max(xs.start + row.iter().rposition(|&p| p < 228).unwrap() + 1);
                    top = top.min(y);
                    bottom = y + 1;
                }
            }
            if left < right {
                widths[c] = widths[c].max(right - left);
                heights[r] = heights[r].max(bottom - top);
                cells.push((r, c, left..right, top..bottom));
            }
        }
    }
    let pad = (line * 2 / 5).max(4);
    let edges = |sizes: Vec<usize>, gap: usize| {
        let mut out = vec![0];
        for size in sizes {
            out.push(out.last().unwrap() + size + gap);
        }
        out
    };
    let columns = edges(widths, 2 * pad);
    let rows = edges(heights, pad * 3);
    let width = *columns.last().unwrap();
    let height = *rows.last().unwrap();
    if width.max(height) > 16384 || width * height > 16 * 1024 * 1024 {
        return image;
    }
    let mut gray = vec![255; width * height];
    for (r, c, xs, ys) in cells {
        let top = rows[r] + (rows[r + 1] - rows[r] - ys.len()) / 2;
        let left = columns[c] + pad;
        for (dy, y) in ys.enumerate() {
            let start = (top + dy) * width + left;
            gray[start..start + xs.len()]
                .copy_from_slice(&image.gray[y * w + xs.start..y * w + xs.end]);
        }
    }
    *grid = Grid { rows, columns };
    let output = Image {
        width,
        height,
        gray,
    };
    if line > 15 {
        resize(&output, grid, 13, line)
    } else {
        output
    }
}

fn extend_edges(edges: &mut Vec<usize>, ink: &[bool]) {
    if ink[..edges[0]].contains(&true) {
        edges.insert(0, 0);
    }
    if ink[*edges.last().unwrap()..].contains(&true) {
        edges.push(ink.len());
    }
}

fn bands(occupied: &[bool], gap: usize) -> Vec<Range<usize>> {
    let mut spans: Vec<Range<usize>> = vec![];
    for (x, &ink) in occupied.iter().enumerate() {
        if ink {
            if let Some(s) = spans.last_mut().filter(|s| x < s.end + gap) {
                s.end = x + 1;
            } else {
                spans.push(x..x + 1);
            }
        }
    }
    spans
}

// The common OCR reader enlarges small inputs. Keep large glyphs around
// 13 px before that enlargement, weighting partially covered edge pixels.
pub fn resize(image: &Image, grid: &mut Grid, target: usize, line: usize) -> Image {
    let scale = |v: usize| (v * target + line / 2) / line;
    let width = scale(image.width).max(1);
    let height = scale(image.height).max(1);
    let axis = |n: usize, total: usize| {
        (0..n).map(move |i| {
            let a = i * total;
            let b = a + total;
            (a / n..b.div_ceil(n)).map(move |x| (x, b.min((x + 1) * n) - a.max(x * n)))
        })
    };
    let mut gray = Vec::with_capacity(width * height);
    for ys in axis(height, image.height) {
        for xs in axis(width, image.width) {
            let mut sum = 0;
            for (y, dy) in ys.clone() {
                for (x, dx) in xs.clone() {
                    sum += image.gray[y * image.width + x] as usize * dx * dy;
                }
            }
            gray.push((sum / (image.width * image.height)) as u8);
        }
    }
    for v in grid.rows.iter_mut().chain(&mut grid.columns) {
        *v = scale(*v);
    }
    Image {
        width,
        height,
        gray,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compacts_both_light_and_dark_forms_and_keeps_empty_column_boundaries() {
        for bg in [0, 255] {
            let mut image = Image {
                width: 600,
                height: 100,
                gray: vec![bg; 60000],
            };
            for x in [20, 425] {
                for y in 30..55 {
                    image.gray[y * 600 + x..y * 600 + x + 15].fill(255 - bg);
                }
            }
            let mut grid = Grid {
                columns: vec![0, 200, 400, 600],
                rows: vec![0, 100],
            };
            let packed = prepare(image, &mut grid);
            assert!(packed.width < 100);
            assert_eq!(grid.columns.len(), 4);
            assert_eq!(grid.rows, [0, packed.height]);
            assert_eq!(*grid.columns.last().unwrap(), packed.width);
            let row = &packed.gray[packed.width * (packed.height / 2)..];
            for i in 0..3 {
                assert_eq!(
                    row[grid.columns[i]..grid.columns[i + 1]].contains(&0),
                    i != 1
                );
            }
        }
    }
    #[test]
    fn cut_off_outer_rules_keep_ink_on_all_sides() {
        let mut image = Image {
            width: 120,
            height: 90,
            gray: vec![255; 10800],
        };
        for y in [5, 35, 65] {
            for x in [5, 45, 85] {
                for j in y..y + 10 {
                    image.gray[j * 120 + x..j * 120 + x + 8].fill(0);
                }
            }
        }
        let mut grid = Grid {
            columns: vec![40, 80],
            rows: vec![30, 60],
        };
        let _ = prepare(image, &mut grid);
        assert_eq!(grid.columns.len(), 4);
        assert_eq!(grid.rows.len(), 4);
    }
    #[test]
    fn compact_borderless_rows_keep_holes_but_not_phantom_blank_rows() {
        let mut image = Image {
            width: 400,
            height: 120,
            gray: vec![255; 48000],
        };
        for (x, y) in [(20, 5), (180, 5), (350, 5), (20, 80), (350, 80)] {
            for j in y..y + 10 {
                image.gray[j * 400 + x..j * 400 + x + 8].fill(0);
            }
        }
        let mut grid = Grid::default();
        let packed = prepare(image, &mut grid);
        assert_eq!(grid.rows.len(), 3);
        assert_eq!(grid.columns.len(), 4);
        assert!(packed.width < 100);
    }
}
