use super::*;

fn image(width: usize, pixels: Vec<Rgb>) -> Image {
    Image {
        width,
        height: pixels.len() / width,
        pixels,
    }
}

fn check(image: &Image, count: usize) -> Vec<Rgb> {
    let result = select(image, count);
    assert_eq!(result.len(), count);
    assert_eq!(result, select(image, count));
    for (i, rgb) in result.iter().enumerate() {
        assert!(!result[..i].contains(rgb));
    }
    let lightness: Vec<_> = result.iter().map(|&rgb| Color::new(rgb).l).collect();
    for &l in &lightness {
        assert!(l >= lightness[0] && l <= lightness[count - 1]);
    }
    assert!(lightness.windows(2).all(|pair| pair[0] - pair[1] < 0.1));
    result
}

#[test]
fn label_luminance_uses_linear_srgb() {
    assert_eq!(luminance([0; 3]), 0.0);
    assert_eq!(luminance([255; 3]), 1.0);
    assert_eq!(luminance([255, 0, 0]), 0.2126);
    assert!((luminance([119; 3]) - 0.184475).abs() < 1e-6);
    assert!((luminance([10; 3]) - 0.00303527).abs() < 1e-7);
}

#[test]
fn tints_and_shades_keep_the_original_color_even_at_the_gamut_edges() {
    for color in [
        [0; 3],
        [255; 3],
        [119; 3],
        [1, 23, 70],
        [10, 155, 255],
        [255, 0, 0],
        [0, 255, 0],
        [255, 255, 0],
    ] {
        for count in 5..=7 {
            let result = check(&image(1, vec![color]), count);
            assert!(result.contains(&color));
            assert!(result.windows(2).all(|p| luminance(p[0]) < luminance(p[1])));
            for rgb in result {
                for i in 0..3 {
                    for j in 0..3 {
                        if color[i] <= color[j] {
                            assert!(rgb[i] <= rgb[j]);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn sparse_designs_keep_close_patches_and_one_pixel_accents() {
    let originals = [
        [41, 57, 17],
        [42, 57, 17],
        [243, 94, 18],
        [93, 175, 245],
        [255; 3],
    ];
    for count in 5..=7 {
        let colors = check(&image(5, originals.to_vec()), count);
        assert!(originals.iter().all(|c| colors.contains(c)));
    }
    for width in [1, 16384] {
        let mut img = image(width, vec![[255; 3]; 16384]);
        img.pixels[9007] = [0; 3];
        let result = check(&img, 7);
        assert_eq!(result[0], [0; 3]);
        assert_eq!(result[6], [255; 3]);
    }
}

#[test]
fn flat_accent_survives_a_much_larger_background_and_type_fringing() {
    let mut pixels = vec![[25, 29, 35]; 100 * 100];
    pixels[3000..6200].fill([43, 47, 52]);
    pixels[7800..9000].fill([196, 246, 120]);
    pixels[9200..9700].fill([237, 242, 235]);
    for i in (0..2500).step_by(6) {
        pixels[i] = [163, 29, 35];
        pixels[i + 2] = [25, 29, 170];
    }
    let accent = [249, 107, 107];
    for y in 65..75 {
        pixels[y * 100 + 35..y * 100 + 45].fill(accent);
    }
    let img = image(100, pixels);
    let result = check(&img, 5);
    assert!(result.contains(&accent), "{result:?}");
    assert!(result.contains(&[196, 246, 120]));
    assert!(result.contains(&[25, 29, 35]));
}

#[test]
fn photographic_gradients_use_real_pixels_and_preserve_small_highlights() {
    let mut pixels = Vec::new();
    for y in 0..180 {
        for x in 0..240 {
            pixels.push([y / 2, x / 2 + 25, y + 45]);
        }
    }
    let accent = [243, 82, 1];
    for row in 30..38 {
        pixels[row * 240 + 100..row * 240 + 108].fill(accent);
    }
    let img = image(240, pixels);
    for count in 5..=7 {
        let colors = check(&img, count);
        assert!(colors.contains(&accent), "{colors:?}");
        assert!(colors.iter().all(|rgb| img.pixels.contains(rgb)));
    }
}

#[test]
fn low_and_high_key_gradients_stay_within_the_original_tonal_range() {
    let near = image(8, (240..248).map(|v| [v; 3]).collect());
    for count in 5..=7 {
        assert!(check(&near, count)
            .iter()
            .all(|rgb| near.pixels.contains(rgb)));
    }
    for start in [0, 175] {
        let img = image(80, (start..start + 80).map(|v| [v; 3]).collect());
        for count in 5..=7 {
            let colors = check(&img, count);
            assert!(colors.iter().all(|rgb| img.pixels.contains(rgb)));
            assert!(colors.windows(2).all(|p| p[0] < p[1]));
        }
    }
}

#[test]
fn existing_row_takes_precedence_over_gradient_frame_labels_and_corner_handle() {
    let row = [
        [211, 90, 75],
        [50, 45, 56],
        [248, 195, 112],
        [24, 140, 172],
        [209, 203, 228],
        [103, 39, 176],
    ];
    let mut im = image(260, vec![[247, 247, 250]; 260 * 200]);
    for y in 5..130 {
        for x in 0..256 {
            im.pixels[y * 260 + 2 + x] = [x as u8, 120, 230];
        }
    }
    for y in 140..185 {
        for x in 0..240 {
            let label = y > 178 && x % 40 > 6 && x % 40 < 27;
            im.pixels[y * 260 + 10 + x] = if label { [255; 3] } else { row[x / 40] };
        }
    }
    for i in 1..14 {
        im.pixels[(200 - i) * 260 + 260 - i] = [0; 3];
    }
    assert_eq!(select(&im, 6), row);
    let expanded = select(&im, 7);
    assert!(expanded.iter().all(|&c| c != [0; 3] && c != [255; 3]));
    assert_eq!(
        expanded
            .iter()
            .filter(|c| row.contains(c))
            .copied()
            .collect::<Vec<_>>(),
        row
    );
    let mut dedup = expanded;
    dedup.sort();
    dedup.dedup();
    assert_eq!(dedup.len(), 7);
}

#[test]
fn vertical_capsules_keep_their_original_order_without_gaps_or_background() {
    let colors = [
        [22, 63, 81],
        [218, 169, 74],
        [126, 18, 45],
        [80, 70, 39],
        [83, 202, 177],
        [151, 88, 212],
        [220, 45, 231],
        [33, 108, 121],
    ];
    let mut im = image(180, vec![[251; 3]; 180 * 240]);
    for (i, color) in colors.iter().enumerate() {
        for y in 0..30usize {
            for x in 10..132usize {
                let dx = x.abs_diff(x.clamp(24, 118));
                if dx * dx + y.abs_diff(15).pow(2) <= 12 * 12 {
                    im.pixels[(30 * i + y) * 180 + x] = *color;
                }
            }
        }
    }
    for count in 5..=7 {
        let palette = select(&im, count);
        assert_eq!(palette.len(), count);
        assert_eq!(palette.first(), colors.first());
        assert_eq!(palette.last(), colors.last());
        assert_eq!(
            palette,
            colors
                .iter()
                .filter(|c| palette.contains(c))
                .copied()
                .collect::<Vec<_>>()
        );
    }
}

#[test]
fn narrow_control_strip_is_not_a_palette_and_tiny_neutral_corner_noise_loses_to_fills() {
    let mut im = image(200, vec![[0; 3]; 200 * 180]);
    for (i, p) in im.pixels.iter_mut().enumerate() {
        let x = i % 200;
        *p = if i < 200 * 8 {
            [(x / 40 * 40) as u8, 56, 154]
        } else {
            [142 + x as u8 / 2, 168, 185]
        };
    }
    assert!(strip::read(&im, 5).is_none());
    let corner = |im: &mut Image, color: Rgb| {
        for row in im.pixels.chunks_mut(200).rev().take(4) {
            row[196..].fill(color);
        }
    };
    corner(&mut im, [0; 3]);
    assert!(!select(&im, 6).contains(&[0; 3]));
    let accent = [237, 27, 39];
    corner(&mut im, accent);
    assert!(select(&im, 6).contains(&accent));
}
