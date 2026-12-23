use super::*;

#[test]
fn changing_the_brush_only_affects_new_marks() {
    let mut doc = Doc::default();
    let mut style = Style {
        color: RED,
        ..Style::default()
    };
    let mut red = Mark::new(Tool::Pen, p(10, 10), &style, 100);
    red.drag(p(100, 10), false);
    assert!(doc.add(red));
    style.color = YELLOW;
    let mut yellow = Mark::new(Tool::Pen, p(10, 30), &style, 300);
    yellow.drag(p(100, 30), false);
    assert!(doc.add(yellow));
    assert_eq!(doc.marks()[0].style.color, RED);
    assert_eq!(doc.marks()[1].style.color, YELLOW);
    let mut pixels = vec![WHITE; 120 * 40];
    assert!(doc.render(&mut pixels, viewport(120, 40), None, None));
    assert_eq!(pixels[10 * 120 + 30], RED);
    assert_eq!(pixels[30 * 120 + 30], YELLOW);
}

#[test]
fn explicit_edits_survive_undo_redo_without_changing_order_or_time() {
    let mut doc = Doc::default();
    let red = gesture(Tool::Arrow, p(10, 10), p(110, 10), RED);
    let mut note = Mark::new(Tool::Text, p(30, 40), &Style::default(), 500);
    note.text = "之前".into();
    assert!(doc.add(red.clone()));
    assert!(doc.add(note.clone()));
    assert!(!doc.replace(0, red.clone()));
    let mut changed = red.clone();
    changed.translate(-90, 60);
    changed.style.color = YELLOW;
    assert!(doc.replace(0, changed.clone()));
    let mut edited = note.clone();
    edited.text = "重新编辑\n文字".into();
    assert!(doc.replace(1, edited.clone()));
    assert!(doc.remove(0));
    assert_eq!(doc.marks(), &[edited.clone()]);
    assert!(doc.undo());
    assert_eq!(doc.marks(), &[changed.clone(), edited]);
    assert!(doc.undo());
    assert!(doc.undo());
    assert_eq!(doc.marks(), &[red, note.clone()]);
    assert!(doc.redo());
    assert_eq!(doc.marks(), &[changed, note]);
    assert_eq!(doc.marks()[0].at_ms, 130);
    assert!(doc.clear());
    assert!(doc.marks().is_empty());
    assert!(!doc.can_redo());
    assert!(doc.can_undo());
    assert!(doc.undo());
    assert_eq!(doc.marks().len(), 2);
}

#[test]
fn hold_keeps_both_endpoints_and_subsequent_drags_straight() {
    for tool in [Tool::Pen, Tool::Mosaic, Tool::Blur, Tool::Cover] {
        let mut m = gesture(tool, p(-10, 0), p(12, 15), BLACK);
        assert!(!m.points.is_empty());
        m.straight();
        assert_eq!((m.a, m.b), (p(-10, 0), p(12, 15)));
        m.drag(p(4, 20), false);
        assert_eq!((m.a, m.b), (p(-10, 0), p(4, 20)));
        assert!(m.points.is_empty());
    }
}

#[test]
fn shape_constraints_and_count_numbering() {
    let mut doc = Doc::default();
    for tool in [Tool::Rect, Tool::Ellipse] {
        let mut m = Mark::new(tool, p(7, 8), &Style::default(), 120);
        assert!(!m.valid());
        m.drag(p(-1, 30), true);
        assert_eq!(m.b, p(-15, 30));
        assert!(m.valid());
    }
    let mut arrow = gesture(Tool::Arrow, p(-30, 10), p(12, 12), RED);
    arrow.drag(p(12, 12), true);
    assert_eq!(arrow.b.y, 10);
    for i in 1..=3 {
        let mut m = Mark::new(Tool::Count, p(i * 50, 20), &Style::default(), 200);
        m.n = doc.next_number();
        assert_eq!(m.n, i as u32);
        assert!(doc.add(m));
    }
    assert!(doc.remove(1));
    assert_eq!(doc.next_number(), 4);
}

#[test]
fn committed_and_draft_preview_keep_layer_order_even_when_editing() {
    let mut doc = Doc::default();
    assert!(doc.add(gesture(Tool::Pen, p(3, 10), p(90, 10), RED)));
    assert!(doc.add(gesture(Tool::Pen, p(50, 0), p(50, 40), BLACK)));
    let mut updated = doc.marks()[0].clone();
    updated.style.color = YELLOW;
    let view = viewport(100, 40);
    let mut preview = vec![WHITE; 4000];
    assert!(doc.render(&mut preview, view, Some(&updated), Some(0)));
    assert_eq!(preview[1050], BLACK);
    assert_eq!(preview[1020], YELLOW);
    assert_eq!(doc.marks()[0].style.color, RED);
    assert!(doc.replace(0, updated.clone()));
    assert_eq!(preview, rendered(&doc, view));
    preview.fill(WHITE);
    assert!(doc.render(&mut preview, view, Some(&updated), None));
    assert_eq!(preview[1050], YELLOW);
    preview.fill(WHITE);
    assert!(doc.render(&mut preview, view, None, Some(0)));
    assert_eq!(preview[1020], WHITE);
    assert_eq!(preview[1050], BLACK);
    assert!(!doc.render(&mut preview[..20], view, None, None));
    assert!(!doc.render(&mut preview, view, Some(&updated), Some(99)));
}

#[test]
fn crop_uses_physical_coordinates_with_no_rescale_or_wrap() {
    let mut m = gesture(Tool::Rect, p(-2, 13), p(-25, 6), RED & 0xffffff);
    m.style.fill = true;
    let mut doc = Doc::default();
    assert!(doc.add(m));
    let pixels = rendered(
        &doc,
        Rect {
            x: -10,
            y: 8,
            w: 10,
            h: 10,
        },
    );
    for (i, c) in pixels.into_iter().enumerate() {
        assert_eq!(
            c,
            if i % 10 < 8 && i / 10 < 5 { RED } else { WHITE },
            "pixel {i}"
        );
    }
}

#[test]
fn moving_to_a_pin_translates_history_and_preserves_redacted_pixels() {
    let mut doc = Doc::default();
    let view = viewport(100, 60);
    let pen = gesture(Tool::Pen, p(2, 6), p(90, 6), RED);
    assert!(doc.add(pen.clone()));
    let mut moved = pen.clone();
    moved.translate(2, 10);
    assert!(doc.replace(0, moved));
    assert!(doc.add(block(Tool::Mosaic, p(12, 2), p(38, 47))));
    assert!(doc.add(block(Tool::Blur, p(45, 3), p(80, 50))));
    let before = rendered(&doc, view);
    assert!(doc.clear());
    assert!(doc.add(gesture(Tool::Arrow, p(25, 25), p(80, 40), RED)));
    assert!(doc.remove(0));
    assert!(doc.undo());
    assert!(doc.undo());
    doc.translate(-111, 29);
    assert!(doc.undo());
    let translated = Rect {
        x: -111,
        y: 29,
        ..view
    };
    assert_eq!(before, rendered(&doc, translated));
    assert_eq!(doc.marks()[0].points, [p(-107, 45), p(-19, 45)]);
    assert!(doc.undo());
    assert!(doc.undo());
    assert!(doc.undo());
    assert_eq!(doc.marks()[0].a, p(-109, 35));
    for _ in 0..5 {
        assert!(doc.redo());
    }
    assert_eq!(doc.marks()[0].a, p(-86, 54));
    assert!(doc.redo());
    assert!(doc.marks().is_empty());
    assert!(!doc.redo());
}

#[test]
fn rebuilding_text_for_an_edit_keeps_the_first_appearance_time() {
    let mut note = Mark::new(Tool::Text, p(12, 8), &Style::default(), 300);
    note.text = "原文".into();
    let mut d = Doc::default();
    assert!(d.add(note));
    let mut replacement = Mark::new(Tool::Text, p(12, 8), &Style::default(), 800);
    replacement.text = "改过的文字".into();
    assert!(d.replace(0, replacement));
    assert_eq!(d.marks()[0].at_ms, 300);
    assert!(d.undo());
    assert!(d.redo());
    assert_eq!(d.marks()[0].at_ms, 300);
}

#[test]
fn moving_the_entire_selection_preserves_vector_and_badge_edges_exactly() {
    let mut doc = Doc::default();
    assert!(doc.add(gesture(Tool::Arrow, p(7, 6), p(222, 47), RED)));
    assert!(doc.add(gesture(Tool::Ellipse, p(30, 35), p(203, 116), YELLOW)));
    assert!(doc.add(gesture(Tool::Count, p(20, 100), p(20, 100), BLACK)));
    let view = viewport(250, 125);
    let original = rendered(&doc, view);
    doc.translate(-1623, 832);
    let shifted = rendered(
        &doc,
        Rect {
            x: -1623,
            y: 832,
            ..view
        },
    );
    let changed = original
        .iter()
        .zip(shifted)
        .filter(|(a, b)| **a != *b)
        .count();
    assert_eq!(changed, 0);
}

#[test]
fn last_twenty_edits_are_reversible_without_losing_any_earlier_pixels() {
    let mut doc = Doc::default();
    for n in 0..25 {
        assert!(doc.add(gesture(Tool::Pen, p(n, 4), p(n + 1, 6), RED)))
    }
    for _ in 0..20 {
        assert!(doc.undo())
    }
    assert!(!doc.undo());
    assert_eq!(doc.marks().len(), 5);
    for _ in 0..20 {
        assert!(doc.redo())
    }
    assert!(!doc.redo());
    assert_eq!(doc.marks().len(), 25);
}

#[test]
fn crop_and_mark_changes_share_one_history_and_pins_cannot_escape_their_crop() {
    let mut doc = Doc::default();
    let a = viewport(222, 101);
    let b = viewport(333, 100);
    assert!(doc.set_crop(Some(a)));
    assert!(doc.add(gesture(Tool::Arrow, p(5, 10), p(20, 44), RED)));
    assert!(doc.set_crop(Some(b)));
    assert!(!doc.set_crop(Some(b)));
    assert!(doc.undo() && doc.crop() == Some(a) && doc.marks().len() == 1);
    assert!(doc.undo() && doc.marks().is_empty());
    assert!(doc.undo() && doc.crop().is_none());
    assert!(doc.redo() && doc.redo() && doc.redo());
    doc.fix_crop(b);
    assert!(doc.undo() && doc.marks().is_empty() && doc.crop() == Some(b));
    assert!(!doc.undo());
    assert!(doc.redo());
    assert!(doc.remove(0));
    assert!(!doc.can_redo());
}
