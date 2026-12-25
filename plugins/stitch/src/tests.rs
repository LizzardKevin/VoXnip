use super::*;
use serde_json::json;

fn img(w: usize, h: usize, gray: u8) -> Image {
    Image {
        w,
        h,
        rgb: vec![gray; w * h * 3],
    }
}

#[test]
fn layouts_preserve_order_and_fill_padding() {
    let images = [img(1, 1, 1), img(1, 1, 2), img(1, 1, 3)];
    for (layout, size, pixels) in [
        ("vertical", (1, 5), vec![1, 0, 2, 0, 3]),
        ("horizontal", (5, 1), vec![1, 0, 2, 0, 3]),
        ("grid", (3, 3), vec![1, 0, 2, 0, 0, 0, 3, 0, 0]),
    ] {
        let out = combine(
            &images,
            &json!({"layout":layout,"gap":"1","background":"black"}),
        )
        .unwrap();
        assert_eq!((out.w, out.h), size);
        assert_eq!(out.rgb.into_iter().step_by(3).collect::<Vec<_>>(), pixels);
    }
}

#[test]
fn reject_large_empty_and_truncated_payloads() {
    assert!(combine(&[img(1, 8192, 0), img(8192, 1, 0)], &json!({})).is_none());
    let mut bytes = Vec::new();
    encode(&img(2, 1, 50), &mut bytes).unwrap();
    let mut data = (bytes.len() as u32).to_le_bytes().to_vec();
    data.extend(bytes);
    assert!(read_images(&data).is_none());
    data.extend_from_within(..);
    assert_eq!(read_images(&data).unwrap()[1].rgb, [50; 6]);
    data.pop();
    assert!(read_images(&data).is_none());
    assert!(read_images(&u32::MAX.to_le_bytes()).is_none());
}

#[test]
fn default_and_legacy_settings_center_originals_without_resampling() {
    let images = [img(3, 1, 35), img(1, 1, 73)];
    let default = combine(&images, &json!({})).unwrap();
    assert_eq!((default.w, default.h), (3, 10));
    assert_eq!(&default.rgb[..9], [35; 9]);
    assert_eq!(&default.rgb[9..81], [255; 72]);
    assert_eq!(
        &default.rgb[81..],
        [255, 255, 255, 73, 73, 73, 255, 255, 255]
    );
    let explicit = combine(
        &images,
        &json!({
            "layout":"vertical","gap":"8","background":"white","fit":"original","columns":"auto"
        }),
    )
    .unwrap();
    assert_eq!(default.rgb, explicit.rgb);
}

#[test]
fn uniform_strips_scale_to_the_smaller_side_and_include_both_edges() {
    for (layout, (w, h), size) in [("vertical", (3, 1), (2, 2)), ("horizontal", (1, 3), (2, 2))] {
        let colors = Image {
            w,
            h,
            rgb: vec![255, 0, 0, 0, 255, 0, 0, 0, 255],
        };
        let images = [colors, img(w.min(2), h.min(2), 19)];
        let out = combine(&images, &json!({"layout":layout,"gap":"0","fit":"uniform"})).unwrap();
        assert_eq!((out.w, out.h), size);
        let pixels = out.rgb.as_chunks::<3>().0;
        assert_eq!(pixels[0], [170, 85, 0]);
        let last = if layout == "vertical" { 1 } else { 2 };
        assert_eq!(pixels[last], [0, 85, 170]);
        assert_eq!(pixels[3 - last], [19; 3]);
        assert_eq!(pixels[3], [19; 3]);
    }
}

#[test]
fn reducing_both_axes_includes_all_four_corners() {
    let mut large = img(3, 3, 0);
    for i in [0, 2, 6, 8] {
        large.rgb[i * 3..i * 3 + 3].copy_from_slice(&[255, 100, 80]);
    }
    let out = combine(&[large, img(1, 1, 13)], &json!({"fit":"uniform","gap":"0"})).unwrap();
    assert_eq!(out.rgb, [113, 44, 36, 13, 13, 13]);
}

#[test]
fn uniform_rounds_proportionally_and_keeps_thin_images_visible() {
    let images = [img(4, 5, 1), img(2, 1, 2), img(100, 1, 3)];
    let out = combine(&images, &json!({"fit":"uniform","gap":"0"})).unwrap();
    assert_eq!((out.w, out.h), (2, 5));
    assert_eq!(
        out.rgb.into_iter().step_by(3).collect::<Vec<_>>(),
        [1, 1, 1, 1, 1, 1, 2, 2, 3, 3]
    );
    let out = combine(
        &images,
        &json!({"layout":"horizontal","fit":"uniform","gap":"0"}),
    )
    .unwrap();
    assert_eq!((out.w, out.h), (103, 1));
}

#[test]
fn uniform_grid_centers_landscape_and_portrait_and_keeps_blank_cell() {
    let images = [img(8, 4, 1), img(4, 8, 2), img(4, 4, 3)];
    let out = combine(
        &images,
        &json!({"layout":"grid","fit":"uniform","gap":"0","background":"gray"}),
    )
    .unwrap();
    assert_eq!((out.w, out.h), (8, 8));
    for (i, pixel) in out.rgb.as_chunks::<3>().0.iter().enumerate() {
        let expected = match (i % 8, i / 8) {
            (0..=3, 1..=2) => 1,
            (5..=6, 0..=3) => 2,
            (0..=3, 4..=7) => 3,
            _ => 230,
        };
        assert_eq!(*pixel, [expected; 3]);
    }
    let original = combine(&images, &json!({"layout":"grid","gap":"0"})).unwrap();
    assert_eq!((original.w, original.h), (12, 12));
}

#[test]
fn grid_columns_preserve_selection_order_and_never_add_empty_columns() {
    let images = [
        img(1, 1, 5),
        img(1, 1, 3),
        img(1, 1, 4),
        img(1, 1, 2),
        img(1, 1, 1),
    ];
    for (n, columns, cols, rows) in [
        (5, "auto", 3, 2),
        (5, "2", 2, 3),
        (5, "3", 3, 2),
        (5, "4", 4, 2),
        (2, "4", 2, 1),
    ] {
        let out = combine(
            &images[..n],
            &json!({"layout":"grid","columns":columns,"gap":"4"}),
        )
        .unwrap();
        assert_eq!((out.w, out.h), (cols * 5 - 4, rows * 5 - 4));
        for (i, image) in images[..n].iter().enumerate() {
            assert_eq!(out.rgb[(i / cols * out.w + i % cols) * 5 * 3], image.rgb[0]);
        }
    }
}

#[test]
fn invalid_options_and_oversized_output_are_rejected() {
    let images = [img(1, 1, 1), img(1, 1, 2)];
    for settings in [
        json!({"fit":"crop"}),
        json!({"columns":"1"}),
        json!({"columns":"5"}),
        json!({"columns":2}),
        json!({"fit":null}),
        json!({"gap":"33"}),
        json!({"background":"red"}),
        json!({"layout":"stack"}),
    ] {
        assert!(combine(&images, &settings).is_none());
    }
    let tall = [img(1, MAX_EDGE / 2, 1), img(1, MAX_EDGE / 2, 2)];
    assert!(combine(&tall, &json!({"gap":"0"})).is_some());
    assert!(combine(&tall, &json!({"fit":"uniform"})).is_none());
}

#[test]
fn sixteen_frames_allowed_but_extra_frame_or_trailing_bytes_fail() {
    let mut png = Vec::new();
    encode(&img(2, 1, 33), &mut png).unwrap();
    let mut frame = (png.len() as u32).to_le_bytes().to_vec();
    frame.extend(png);
    assert_eq!(read_images(&frame.repeat(16)).unwrap().len(), 16);
    assert!(read_images(&frame.repeat(17)).is_none());
    let mut data = frame.repeat(2);
    data.push(0);
    assert!(read_images(&data).is_none());
}
