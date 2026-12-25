use super::Image;

pub fn fit(image: &Image, max_w: usize, max_h: usize) -> (usize, usize) {
    // Round the other dimension to the nearest pixel, including very thin strips.
    if image.w * max_h >= image.h * max_w {
        (max_w, ((image.h * max_w + image.w / 2) / image.w).max(1))
    } else {
        (((image.w * max_h + image.h / 2) / image.h).max(1), max_h)
    }
}

// Map a destination pixel to all overlapping source pixels. In these integer
// units each source pixel spans 'target' and the weights sum to 'source'.
fn spans(index: usize, source: usize, target: usize) -> impl Iterator<Item = (usize, usize)> {
    let start = index * source;
    let end = start + source;
    (start / target..end.div_ceil(target)).map(move |pixel| {
        let left = pixel * target;
        (pixel, end.min(left + target) - start.max(left))
    })
}

pub fn draw(canvas: &mut Image, image: &Image, x: usize, y: usize, w: usize, h: usize) {
    let area = image.w * image.h;
    let rows = canvas.rgb.chunks_exact_mut(canvas.w * 3).skip(y).take(h);
    for (j, row) in rows.enumerate() {
        let dest = &mut row[x * 3..(x + w) * 3];
        if (w, h) == (image.w, image.h) {
            dest.copy_from_slice(&image.rgb[j * w * 3..(j + 1) * w * 3]);
            continue;
        }
        // Area averaging preserves narrow strokes and edge pixels on reduction.
        for (i, pixel) in dest.as_chunks_mut::<3>().0.iter_mut().enumerate() {
            let mut sum = [area / 2; 3];
            for (sy, weight_y) in spans(j, image.h, h) {
                for (sx, weight_x) in spans(i, image.w, w) {
                    let offset = (sy * image.w + sx) * 3;
                    let weight = weight_x * weight_y;
                    for (channel, value) in sum.iter_mut().enumerate() {
                        *value += image.rgb[offset + channel] as usize * weight;
                    }
                }
            }
            *pixel = sum.map(|value| (value / area) as u8);
        }
    }
}
