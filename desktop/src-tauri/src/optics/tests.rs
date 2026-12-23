use super::*;

fn luminance(pixel: u32) -> f32 {
    let [r, g, b] = rgb(pixel).map(|c| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

fn contrast(a: u32, b: u32) -> f32 {
    let a = luminance(a);
    let b = luminance(b);
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[test]
fn labels_clear_on_bright_dark_and_coloured_desktops() {
    let rect = Rect {
        x: 0,
        y: 0,
        w: 128,
        h: 52,
    };
    let brands: serde_json::Value =
        serde_json::from_str(include_str!("../../../../prototype/themes.json")).unwrap();
    for dark in [true, false] {
        let lens = Glass { scale: 1., dark };
        let ink = if dark { 0xf4f5f6 } else { 0x242831 };
        for bg in [
            0x000000, 0xffffff, 0x808080, 0xff0000, 0x00ff00, 0x0000ff, 0xffff00, 0xff00ff,
            0x00ffff,
        ] {
            let mut data = vec![bg; 128 * 52];
            lens.paint(&mut data, 128, rect, 26., Finish::Panel);
            for y in 14..38 {
                let ratio = contrast(ink, data[y * 128 + 50]);
                assert!(
                    ratio >= 4.5,
                    "调整玻璃中心的透光量，背景 {bg:06x} 和文字 {ink:06x} 对比度只有 {ratio}"
                );
            }

            let mut hover = data.clone();
            lens.paint(
                &mut hover,
                128,
                Rect {
                    x: 7,
                    y: 7,
                    w: 114,
                    h: 38,
                },
                13.,
                Finish::Hover,
            );
            for y in 18..34 {
                let ratio = contrast(ink, hover[y * 128 + 64]);
                assert!(
                    ratio >= 4.5,
                    "减弱悬停底色和高光，背景 {bg:06x} 上的文字对比度只有 {ratio}"
                );
            }

            for value in brands.as_object().unwrap().values() {
                let tone = u32::from_str_radix(&value.as_str().unwrap()[1..], 16).unwrap();
                let mut test = data.clone();
                lens.paint(&mut test, 128, rect, 26., Finish::Accent(tone));
                assert!(
                    contrast(0x1b2028, test[26 * 128 + 64]) >= 4.5,
                    "请为主题 {tone:06x} 选择更清晰的主按钮文字颜色"
                );
            }
        }
    }
}

#[test]
fn panel_preserves_subtle_stripes_and_bends_a_distant_marker_into_the_rim() {
    for dark in [true, false] {
        for scale in [1., 1.25, 1.5, 2.] {
            let lens = Glass { scale, dark };
            let w = (128. * scale) as usize;
            let h = (52. * scale) as usize;
            let rect = Rect {
                x: 0,
                y: 0,
                w: w as i32,
                h: h as i32,
            };
            let mut pixels: Vec<_> = (0..w * h)
                .map(|i| {
                    let x = (i % w) as f32 / scale;
                    if (23.0..28.0).contains(&x) {
                        0xff2222
                    } else if x % 12. < 6. {
                        0x303030
                    } else {
                        0x989898
                    }
                })
                .collect();
            lens.paint(&mut pixels, w, rect, 26. * scale, Finish::Panel);
            let row = &pixels[w * (h / 2)..][..w];
            let (min, max) = row[w / 2..w * 3 / 4]
                .iter()
                .map(|p| p >> 8 & 255)
                .fold((255, 0), |(min, max), g| (min.min(g), max.max(g)));
            assert!(
                max - min >= 15,
                "请降低中心的模糊或遮盖量，{scale} 倍下的条纹几乎消失"
            );
            assert!(
                row[..(3. * scale) as usize]
                    .iter()
                    .copied()
                    .map(rgb)
                    .any(|[r, g, _]| r - g > 0.55),
                "请检查 {scale} 倍下的边缘折射，距左边约 25 像素的红条应出现在外沿"
            );
        }
    }
}

#[test]
fn edge_refracts_real_content_without_reading_a_neighbouring_region() {
    let rect = Rect {
        x: 6,
        y: 4,
        w: 144,
        h: 52,
    };
    let width = 156;
    let lens = Glass {
        scale: 1.,
        dark: true,
    };
    let mut blank = vec![0xff101010; width * 60];
    let mut stripe = blank.clone();
    for y in 4..56 {
        stripe[y * width + 20..y * width + 25].fill(0xffed2210)
    }
    let original = stripe.clone();
    for pixels in [&mut blank, &mut stripe] {
        lens.paint(pixels, width, rect, 26., Finish::Panel);
    }
    let mid = width * 30;
    assert!(
        (9..=11).any(|i| rgb(stripe[mid + i])[0] - rgb(blank[mid + i])[0] > 0.50),
        "内侧色条应沿弧面折到玻璃边缘"
    );
    assert_eq!(blank[mid + 70], stripe[mid + 70]);
    for (i, p) in stripe.iter().enumerate() {
        if !(6..150).contains(&(i % width)) || !(4..56).contains(&(i / width)) {
            assert_eq!(*p, original[i], "玻璃只能写入控件范围");
        }
    }
    assert_eq!(stripe[width * 4 + 6], original[width * 4 + 6]);

    let mut outside = original;
    for (i, p) in outside.iter_mut().enumerate() {
        if !(6..150).contains(&(i % width)) || !(4..56).contains(&(i / width)) {
            *p = 0xffff00ff;
        }
    }
    lens.paint(&mut outside, width, rect, 26., Finish::Panel);
    for row in 4..56 {
        let strip = row * width + 6..row * width + 150;
        assert_eq!(
            outside[strip.clone()],
            stripe[strip],
            "请只取样玻璃下方的预览，不要混入周围窗口"
        );
    }
}

#[test]
fn partial_pills_and_hover_lenses_clip_at_screen_edges() {
    for scale in [1., 1.25, 1.5, 2.] {
        let mut data = vec![0xff102030; 80 * 64];
        let lens = Glass { scale, dark: false };
        lens.paint(
            &mut data,
            80,
            Rect {
                x: -21,
                y: 5,
                w: 122,
                h: 52,
            },
            26.,
            Finish::Panel,
        );
        let button = Rect {
            x: 48,
            y: 18,
            w: 40,
            h: 40,
        };
        let before = data[36 * 80 + 68];
        lens.paint(&mut data, 80, button, 16., Finish::Hover);
        assert_ne!(data[36 * 80 + 68], before);
        assert_eq!(data[0], 0xff102030);
        assert_eq!(data[63 * 80 + 79], 0xff102030);
    }
}
