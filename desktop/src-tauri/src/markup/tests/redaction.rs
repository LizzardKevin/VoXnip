use super::*;

#[test]
fn a_later_mosaic_replaces_even_the_previous_ink_in_the_preview_and_output() {
    let mut doc = Doc::default();
    let mut stroke = gesture(Tool::Pen, p(0, 11), p(50, 11), RED);
    stroke.style.width = 2;
    assert!(doc.add(stroke));
    let view = viewport(48, 32);
    let mask = block(Tool::Mosaic, p(31, 25), p(9, 7));
    let mut preview = vec![WHITE; 48 * 32];
    assert!(doc.render(&mut preview, view, Some(&mask), None));
    assert!(doc.add(mask));
    let pixels = rendered(&doc, view);
    assert_eq!(preview, pixels);
    let middle = pixels[11 * 48 + 20];
    assert_ne!(middle, RED);
    assert_ne!(middle, WHITE);
    for y in 8..16 {
        for x in 16..24 {
            assert_eq!(pixels[y * 48 + x], middle);
        }
    }
    assert_eq!(pixels[11 * 48 + 8], RED);
    assert_eq!(pixels[11 * 48 + 31], RED);
    assert!(doc.add(gesture(Tool::Pen, p(0, 11), p(40, 11), YELLOW)));
    assert_eq!(rendered(&doc, view)[11 * 48 + 20], YELLOW);
}

#[test]
fn cover_is_opaque_across_a_freehand_corner_and_only_inside_the_mask() {
    let mut m = gesture(Tool::Cover, p(5, 5), p(45, 60), 0x101030);
    m.drag(p(80, 5), false);
    let mut doc = Doc::default();
    assert!(doc.add(m));
    let pixels = rendered(&doc, viewport(90, 70));
    for point in [p(0, 0), p(45, 60), p(45, 69), p(80, 5)] {
        assert_eq!(pixels[(point.y * 90 + point.x) as usize], 0xff101030);
    }
    assert!(pixels.iter().all(|&c| c == 0xff101030 || c == WHITE));
    assert_eq!(pixels[5 * 90 + 45], WHITE);
    assert_eq!(doc.hit(p(45, 5), 1), None);
    assert_eq!(doc.hit(p(45, 60), 0), Some(0));
}

#[test]
fn blur_interpolates_and_keeps_the_mask_edge_clean() {
    let view = viewport(64, 48);
    let mut pixels = vec![BLACK; 64 * 48];
    for row in pixels.as_chunks_mut::<64>().0 {
        row[32..].fill(WHITE);
    }
    let mask = gesture(Tool::Blur, p(5, 20), p(60, 20), RED);
    assert!(Doc::default().render(&mut pixels, view, Some(&mask), None));
    let line = &pixels[20 * 64..21 * 64];
    assert!(
        line[29] > BLACK
            && line[29] < line[30]
            && line[30] < line[31]
            && line[31] < line[32]
            && line[32] < line[33]
            && line[33] < WHITE
    );
    assert!(pixels.iter().all(|&c| c >> 24 == 255));
    assert_eq!(pixels[31], BLACK);
    assert_eq!(pixels[32], WHITE);
}

#[test]
fn grid_is_stable_when_the_gesture_grows_and_masks_do_not_leak_edge_pixels() {
    let view = Rect {
        x: -16,
        y: -16,
        w: 49,
        h: 49,
    };
    let source: Vec<_> = (0..49 * 49)
        .map(|i| if i % 2 == 0 { BLACK } else { WHITE })
        .collect();
    for tool in [Tool::Mosaic, Tool::Blur] {
        let mut mark = block(tool, p(32, 32), p(-2, -3));
        let mut before = source.clone();
        let mut after = source.clone();
        assert!(Doc::default().render(&mut before, view, Some(&mark), None));
        mark.drag(p(-15, -14), false);
        assert!(Doc::default().render(&mut after, view, Some(&mark), None));
        for y in 13..48 {
            for x in 14..48 {
                let i = y * 49 + x;
                assert_eq!(before[i], after[i]);
                assert!(after[i] != BLACK && after[i] != WHITE);
            }
        }
        let edge = block(tool, p(30, 30), p(33, 33));
        assert!(Doc::default().render(&mut after, view, Some(&edge), None));
        assert_ne!(after[49 * 49 - 1], source[49 * 49 - 1]);
    }
}

#[test]
fn wide_freehand_and_rectangular_masks_give_the_same_result_on_shared_pixels() {
    for tool in [Tool::Mosaic, Tool::Blur, Tool::Cover] {
        for width in [6, 11, 16, 24, 32] {
            let view = Rect {
                x: -15,
                y: -6,
                w: 43,
                h: 13,
            };
            let mut a: Vec<_> = (0..view.w * view.h)
                .map(|i| 0xff000000 | (i as u32 * 12077))
                .collect();
            let mut b = a.clone();
            let mut m = gesture(tool, p(-20, 0), p(35, 0), RED);
            m.style.width = width;
            assert!(Doc::default().render(&mut a, view, Some(&m), None));
            let mut rect = block(tool, p(-15, -6), p(28, 7));
            rect.style = m.style;
            assert!(Doc::default().render(&mut b, view, Some(&rect), None));
            assert!(a == b, "{tool:?} {width}");
        }
    }
}
