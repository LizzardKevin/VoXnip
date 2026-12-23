use super::*;

#[test]
fn hit_testing_respects_empty_centres_and_real_paths() {
    let mut doc = Doc::default();
    assert!(doc.add(gesture(Tool::Arrow, p(5, 5), p(95, 95), RED)));
    assert!(doc.add(gesture(Tool::Ellipse, p(10, 10), p(90, 90), BLACK)));
    assert_eq!(doc.hit(p(50, 50), 2), Some(0));
    assert_eq!(doc.hit(p(50, 10), 2), Some(1));
    assert_eq!(doc.hit(p(20, 80), 1), Some(1));
    assert_eq!(doc.hit(p(10, 90), 1), None);
    assert_eq!(doc.hit(p(22, 51), 2), None);
    let mut fill = doc.marks()[1].clone();
    fill.style.fill = true;
    assert!(doc.replace(1, fill));
    assert_eq!(doc.hit(p(50, 50), 0), Some(1));
    let mut pen = gesture(Tool::Pen, p(-100, 5), p(-50, 90), BLACK);
    pen.drag(p(-10, 5), false);
    assert!(doc.add(pen));
    assert_eq!(doc.hit(p(-50, 10), 3), None);
    assert_eq!(doc.hit(p(-100, 5), 0), Some(2));
}

#[test]
fn arrows_have_visible_heads_and_bounds_include_every_pixel() {
    for arrow in [Arrow::Solid, Arrow::Open, Arrow::Double, Arrow::Dash] {
        let mut m = gesture(Tool::Arrow, p(18, 35), p(142, 35), RED);
        m.style.arrow = arrow;
        let bounds = m.bounds();
        let mut doc = Doc::default();
        assert!(doc.add(m));
        let pixels = rendered(&doc, viewport(160, 70));
        for (i, color) in pixels.iter().enumerate().filter(|(_, c)| **c != WHITE) {
            let (x, y) = ((i % 160) as i32, (i / 160) as i32);
            assert!(
                x >= bounds.x
                    && x < bounds.x + bounds.w
                    && y >= bounds.y
                    && y < bounds.y + bounds.h,
                "{x},{y} {arrow:?} {color:x}"
            );
            assert_eq!(color >> 24, 255);
        }
        let wing = |x: usize| (x..x + 30).any(|i| pixels[24 * 160 + i] != WHITE);
        assert!(wing(110), "{arrow:?}");
        assert_eq!(wing(18), arrow == Arrow::Double);
        assert!(pixels.iter().any(|v| *v != WHITE && *v != RED));
        assert_eq!(
            pixels[(35 * 160 + 20)..(35 * 160 + 105)].contains(&WHITE),
            arrow == Arrow::Dash
        );
    }
}

#[test]
fn strokes_support_smoothing_dots_round_corners_and_translucency() {
    let view = viewport(100, 100);
    let paint = |m: Mark| {
        let mut doc = Doc::default();
        assert!(doc.add(m));
        rendered(&doc, view)
    };
    let mut m = gesture(Tool::Pen, p(10, 90), p(50, 10), BLACK);
    m.drag(p(90, 90), false);
    let weak = paint(m.clone());
    m.style.smooth = Smooth::Strong;
    assert_ne!(weak, paint(m.clone()));
    m.style.smooth = Smooth::Off;
    assert_eq!(paint(m)[1050], BLACK);
    let mut dot = gesture(Tool::High, p(50, 50), p(50, 50), BLACK);
    dot.style.alpha = 128;
    assert_eq!(paint(dot)[5050], 0xff7f7f7f);
    let mut rect = gesture(Tool::Rect, p(10, 10), p(90, 90), RED);
    rect.style.fill = true;
    assert_eq!(paint(rect.clone())[1010], RED);
    rect.style.round = true;
    assert_eq!(paint(rect)[1010], WHITE);
}

#[test]
fn smoothing_a_symmetric_corner_keeps_its_centre_on_the_same_axis() {
    for smooth in [Smooth::Light, Smooth::Strong] {
        let mut m = gesture(Tool::Pen, p(10, 90), p(60, 10), BLACK);
        m.drag(p(110, 90), false);
        m.style.smooth = smooth;
        let mut d = Doc::default();
        assert!(d.add(m));
        let pixels = rendered(&d, viewport(120, 100));
        let top = pixels
            .as_chunks::<120>()
            .0
            .iter()
            .find(|row| row.iter().any(|&c| c != WHITE))
            .unwrap();
        let left = top.iter().position(|&c| c != WHITE).unwrap();
        let right = top.iter().rposition(|&c| c != WHITE).unwrap();
        assert!(
            (left + right).abs_diff(119) <= 2,
            "{smooth:?}: {left}..{right}"
        );
    }
}

#[test]
fn polyline_records_corner_snapping_and_exposes_editable_endpoints() {
    let mut m = Mark::new(Tool::Polyline, p(12, 30), &Style::default(), 7);
    assert_eq!(m.points, [m.a]);
    assert!(!m.valid());
    m.drag(p(12, 30), false);
    assert_eq!(m.points.len(), 1);
    m.drag(p(115, 45), false);
    m.drag(p(116, 105), true);
    assert_eq!(m.points, [p(12, 30), p(115, 45), p(115, 105)]);
    assert_eq!(m.b, p(115, 105));
    assert!(m.move_vertex(1, p(85, 45)));
    assert!(!m.move_vertex(1, p(85, 45)));
    assert!(m.move_vertex(0, p(-12, 35)));
    assert!(m.move_vertex(2, p(135, 140)));
    assert_eq!((m.a, m.b), (p(-12, 35), p(135, 140)));
    assert!(!m.move_vertex(3, p(0, 0)));
    assert!(m.valid());
    m.straight();
    assert_eq!(m.points.len(), 3);
}

#[test]
fn arrow_and_two_point_polyline_match_for_every_head_and_no_head() {
    let view = viewport(185, 72);
    for kind in [
        Arrow::Solid,
        Arrow::Open,
        Arrow::Double,
        Arrow::Dash,
        Arrow::None,
    ] {
        let mut a = gesture(Tool::Arrow, p(12, 35), p(167, 35), RED);
        let mut b = gesture(Tool::Polyline, p(12, 35), p(167, 35), RED);
        a.style.arrow = kind;
        b.style.arrow = kind;
        let mut one = Doc::default();
        let mut two = Doc::default();
        assert!(one.add(a));
        assert!(two.add(b));
        let pixels = rendered(&one, view);
        assert_eq!(pixels, rendered(&two, view));
        assert_eq!(
            pixels[24 * 185..25 * 185].iter().any(|&c| c != WHITE),
            kind != Arrow::None
        );
        assert!(
            pixels[35 * 185 + 142..35 * 185 + 164]
                .iter()
                .all(|&c| c == RED),
            "{kind:?}"
        );
    }
}

#[test]
fn both_arrowheads_follow_their_own_segment_and_skip_repeated_vertices() {
    let mut m = gesture(Tool::Polyline, p(20, 36), p(152, 36), RED);
    m.drag(p(152, 164), false);
    m.points.insert(0, m.a);
    m.points.push(m.b);
    m.style.arrow = Arrow::Double;
    let mut doc = Doc::default();
    assert!(doc.add(m.clone()));
    let view = viewport(200, 200);
    let before = rendered(&doc, view);
    assert_eq!(before[36 * 200 + 80], RED);
    assert_eq!(before[95 * 200 + 152], RED);
    assert_eq!(before[100 * 200 + 84], WHITE);
    assert_eq!(before[26 * 200 + 47], RED);
    assert_eq!(before[137 * 200 + 142], RED);
    assert_eq!(doc.hit(p(142, 137), 0), Some(0));
    assert_eq!(doc.hit(p(50, 36), 0), Some(0));
    assert_eq!(doc.hit(p(152, 80), 0), Some(0));
    assert_eq!(doc.hit(p(85, 100), 0), None);
    m.style.arrow = Arrow::None;
    assert!(doc.replace(0, m));
    let no_heads = rendered(&doc, view);
    assert_eq!(no_heads[26 * 200 + 47], WHITE);
    assert_eq!(no_heads[137 * 200 + 142], WHITE);
}

#[test]
fn moving_one_corner_does_not_change_other_vertices_and_history_moves_as_a_group() {
    let mut m = gesture(Tool::Polyline, p(12, 30), p(107, 30), RED);
    m.drag(p(107, 100), false);
    m.style.arrow = Arrow::Dash;
    let mut doc = Doc::default();
    assert!(doc.add(m.clone()));
    let view = viewport(170, 150);
    let old = rendered(&doc, view);
    for x in 12..108 {
        assert_eq!(doc.hit(p(x, 30), 0), Some(0));
    }
    assert!(m.move_vertex(1, p(12, 100)));
    m.style.color = YELLOW;
    assert_eq!(m.points, [p(12, 30), p(12, 100), p(107, 100)]);
    let mut preview = vec![WHITE; old.len()];
    assert!(doc.render(&mut preview, view, Some(&m), Some(0)));
    assert!(doc.replace(0, m));
    doc.translate(-51, 42);
    let moved = Rect {
        x: -51,
        y: 42,
        ..view
    };
    assert_eq!(rendered(&doc, moved), preview);
    assert!(doc.undo());
    assert_eq!(rendered(&doc, moved), old);
    assert!(doc.redo());
    assert_eq!(rendered(&doc, moved), preview);
}

#[test]
fn a_short_last_segment_still_has_a_visible_head_outside_the_shaft() {
    let mut m = gesture(Tool::Polyline, p(12, 30), p(94, 30), RED);
    m.drag(p(94, 41), false);
    let mut d = Doc::default();
    assert!(d.add(m));
    let pixels = rendered(&d, viewport(130, 65));
    assert!((18..40).any(|y| pixels[y * 130 + 100] != WHITE));
}

#[test]
fn editing_the_public_vertex_list_updates_the_endpoints_on_commit() {
    let mut m = Mark::new(Tool::Polyline, p(0, 0), &Style::default(), 0);
    m.points = vec![p(10, 10), p(90, 30), p(90, 100)];
    m.drag(p(92, 140), true);
    assert_eq!(m.points.last(), Some(&p(90, 140)));
    let mut d = Doc::default();
    assert!(d.add(m));
    let mut changed = d.marks()[0].clone();
    assert_eq!((changed.a, changed.b), (p(10, 10), p(90, 140)));
    changed.points.pop();
    assert!(d.replace(0, changed));
    assert_eq!(d.marks()[0].b, p(90, 100));
}
