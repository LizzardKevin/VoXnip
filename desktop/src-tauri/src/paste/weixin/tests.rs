use super::*;

// A synthetic Weixin 4.2 client: editor outline, action button and insertion
// point only. Never use a real conversation as a fixture.
fn sample(light: bool, scale: usize, caret: Option<usize>, selected: bool) -> Vec<u32> {
    let (base, line, button) = if light {
        (0xffffff, 0xdddddd, 0xf0f0f0)
    } else {
        (0x1e1e1f, 0x2c2c2d, 0x29292a)
    };
    let mut image = vec![base; 800 * 400 * scale * scale];
    let mut fill = |x: usize, y: usize, w: usize, h: usize, color| {
        for row in y * scale..(y + h) * scale {
            let start = row * 800 * scale + x * scale;
            image[start..start + w * scale].fill(color);
        }
    };
    fill(180, 160, 608, 2, line);
    fill(180, 386, 608, 2, line);
    fill(180, 160, 2, 228, line);
    fill(786, 160, 2, 228, line);
    fill(723, 352, 53, 27, button);
    if selected {
        fill(194, 172, 37, 19, if light { 0xb4eed2 } else { 0x2e5d40 });
    }
    if let Some(x) = caret {
        fill(x, 172, 2, 19, if light { 0x07c160 } else { 0x00a361 });
    }
    image
}

#[test]
fn opaque_weixin_requires_a_restored_caret_inside_the_same_unselected_composer() {
    for light in [false, true] {
        for scale in [1, 2] {
            let inspect =
                |x, selected| inspect(&sample(light, scale, x, selected), 800 * scale, 96 * scale);
            let visible = inspect(Some(194), false).unwrap();
            let blink = inspect(None, false).unwrap();
            assert!(visible.accepts(&visible));
            let pixels = sample(light, scale, Some(194), false);
            let (width, height, ..) = visible.bounds;
            let cropped: Vec<_> = pixels
                .chunks_exact(800 * scale)
                .skip(400 * scale - height)
                .flat_map(|row| row[row.len() - width..].iter().copied())
                .collect();
            assert!(visible.accepts(&super::inspect(&cropped, width, 96 * scale).unwrap()));
            assert!(blink.accepts(&visible));
            assert!(!visible.accepts(&blink));
            assert!(!blink.accepts(&blink));
            assert!(!visible.accepts(&inspect(Some(260), false).unwrap()));
            assert!(inspect(Some(231), true).is_none());
            assert!(inspect(None, true).is_none());
        }
    }
}

#[test]
fn search_login_empty_windows_and_changed_drafts_do_not_qualify() {
    let mut pixels = sample(false, 1, Some(194), false);
    let original = inspect(&pixels, 800, 96).unwrap();
    pixels[180 * 800 + 240] = 0xffffff;
    assert!(!original.accepts(&inspect(&pixels, 800, 96).unwrap()));
    pixels[350 * 800..385 * 800].fill(0x1e1e1f);
    assert!(inspect(&pixels, 800, 96).is_none());
    assert!(inspect(&[0; 200], 20, 96).is_none());
    assert!(inspect(&vec![0x1e1e1f; 800 * 400], 800, 96).is_none());
    for other in ["Qt51514QWindowIconPreview", "Other", "QtQWindowIcon"] {
        assert!(!host_class(other));
    }
    assert!(host_class("Qt51514QWindowIcon"));
}
