use std::collections::HashMap;

pub const MAX_AREA: usize = 8_847_360;
const MAX_PIXELS: usize = 24_000_000;
const MAX_ROWS: usize = 32_768;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Ready,
    Gap,
    Full,
}

pub struct Strip {
    width: usize,
    pixels: Vec<u32>,
    previous: Vec<u64>,
}

// Ignore the outer gutter (scrollbars), but keep those pixels in the output.
fn rows(frame: &[u32], width: usize) -> Vec<u64> {
    use std::hash::{DefaultHasher, Hasher};
    let gutter = (width / 16).min(32);
    frame
        .chunks_exact(width)
        .map(|row| {
            let mut hash = DefaultHasher::new();
            for &p in row[gutter..width - gutter]
                .iter()
                .step_by((width / 256).max(1))
            {
                hash.write_u32(p & 0xffffff);
            }
            hash.finish()
        })
        .collect()
}

// The cut lies in the moving overlap. Keep everything above it from the
// first page and below it from the last, including fixed headers and footers.
fn overlap(old: &[u64], new: &[u64]) -> Option<(usize, usize)> {
    let top = old.iter().zip(new).position(|(a, b)| a != b)?;
    let end = old.iter().zip(new).rposition(|(a, b)| a != b)? + 1;
    let mut positions = HashMap::<_, Vec<_>>::new();
    for (i, &row) in old.iter().enumerate().take(end).skip(top) {
        positions.entry(row).or_default().push(i);
    }
    let mut votes = vec![0usize; end - top];
    let mut unique = vec![0usize; end - top];
    for (i, row) in new.iter().enumerate().take(end).skip(top) {
        // Flat backgrounds and repeated dividers cannot establish motion.
        if let Some(indices) = positions.get(row).filter(|v| v.len() <= 6) {
            for &j in indices {
                if j > i {
                    votes[j - i] += 1;
                    if indices.len() == 1 {
                        unique[j - i] += 1;
                    }
                }
            }
        }
    }
    let (dy, &support) = votes.iter().enumerate().max_by_key(|(_, v)| **v)?;
    let count = end - top - dy;
    if support < 4
        || unique[dy] < 2
        || count < 16.max((end - top) / 6)
        || votes
            .iter()
            .enumerate()
            .any(|(i, &v)| i != dy && v * 5 >= support * 4)
    {
        return None;
    }
    let matches = (top..end - dy).filter(|&i| old[i + dy] == new[i]).count();
    (matches * 10 >= count * 9).then_some((dy, top + count / 2))
}

impl Strip {
    pub fn new(width: usize, pixels: Vec<u32>) -> Self {
        Self {
            width,
            previous: rows(&pixels, width),
            pixels,
        }
    }

    pub fn height(&self) -> usize {
        self.pixels.len() / self.width
    }

    pub fn push(&mut self, frame: &[u32]) -> State {
        let new = rows(frame, self.width);
        if new == self.previous {
            return State::Ready;
        }
        let Some((dy, cut)) = overlap(&self.previous, &new) else {
            return State::Gap;
        };
        let height = self.height() + dy;
        if height > MAX_ROWS || height * self.width > MAX_PIXELS {
            return State::Full;
        }
        self.pixels
            .truncate((height - new.len() + cut) * self.width);
        self.pixels.extend_from_slice(&frame[cut * self.width..]);
        self.previous = new;
        State::Ready
    }

    pub fn into_image(mut self) -> crate::output::Image {
        for pixel in &mut self.pixels {
            *pixel |= 0xff00_0000;
        }
        crate::output::Image {
            width: self.width as i32,
            height: self.height() as i32,
            pixels: self.pixels,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const WIDTH: usize = 128;
    fn page(start: usize, len: usize) -> Vec<u32> {
        let mut image = vec![0x123456; WIDTH * 14];
        for y in start..start + len {
            for x in 0..WIDTH {
                image.push(if y % 31 < 8 {
                    0xffffff
                } else {
                    (y * 257 + x) as u32
                });
            }
        }
        image.extend(vec![0xaa66ee; WIDTH * 10]);
        image
    }

    #[test]
    fn arbitrary_gaps_and_reverse_scroll_preserve_last_good_frame() {
        let mut strip = Strip::new(WIDTH, page(0, 150));
        for offset in [7, 7, 61, 87, 170] {
            assert_eq!(strip.push(&page(offset, 150)), State::Ready);
            assert_eq!(strip.pixels, page(0, 150 + offset));
        }
        for offset in [20, 500, 302] {
            assert_eq!(strip.push(&page(offset, 150)), State::Gap);
            assert_eq!(strip.pixels, page(0, 320));
        }
        assert_eq!(strip.push(&page(222, 150)), State::Ready);
        assert_eq!(strip.pixels, page(0, 372));
    }

    #[test]
    fn ignore_moving_scrollbar_and_refuse_ambiguous_content() {
        let mut strip = Strip::new(WIDTH, page(0, 150));
        let mut next = page(80, 150);
        for row in next.chunks_mut(WIDTH) {
            row[WIDTH - 2] = 0;
        }
        assert_eq!(strip.push(&next), State::Ready);
        assert_eq!(strip.height(), 254);
        let repeating = (0..180).map(|y| y % 12).collect::<Vec<_>>();
        let mut shifted = repeating.clone();
        shifted.rotate_left(7);
        assert_eq!(overlap(&repeating, &shifted), None);
        let cycle = (0..90).map(|y| y % 30).collect::<Vec<_>>();
        let mut shifted = cycle.clone();
        shifted.rotate_left(13);
        assert_eq!(overlap(&cycle, &shifted), None);
    }

    #[test]
    fn limit_never_truncates_a_completed_page() {
        let mut strip = Strip::new(WIDTH, page(0, 150));
        strip.pixels.resize(WIDTH * MAX_ROWS, 0);
        assert_eq!(strip.push(&page(60, 150)), State::Full);
        assert_eq!(strip.height(), MAX_ROWS);
    }

    #[test]
    fn output_is_top_down_opaque_rgb() {
        let image = Strip::new(WIDTH, page(0, 150)).into_image();
        assert_eq!((image.width, image.height), (WIDTH as i32, 174));
        assert_eq!(image.pixels[0], 0xff123456);
        assert_eq!(image.pixels.last(), Some(&0xffaa66ee));
    }
}
