use super::*;

#[test]
fn text_uses_measured_multiline_bounds_and_renders_real_ink_on_both_lines() {
    let mut note = Mark::new(
        Tool::Text,
        p(10, 10),
        &Style {
            color: BLACK,
            ..Style::default()
        },
        500,
    );
    note.text = "截语".to_string();
    let one = note.bounds();
    note.text = "截语\r\nVoXnip & 42".to_string();
    let two = note.bounds();
    let layout = note.text_layout().unwrap();
    assert_eq!(layout.lines.len(), 2);
    // Fallback typefaces for different scripts may have different line heights.
    assert!(two.h > one.h && two.w > one.w && one.w > 0 && one.h > 0);
    assert!(layout.lines[1].y + layout.lines[1].height <= two.bottom());
    let mut doc = Doc::default();
    assert!(doc.add(note.clone()));
    let view = viewport(340, 160);
    let pixels = rendered(&doc, view);
    let split = layout.lines[1].y as usize * 340;
    for line in [&pixels[..split], &pixels[split..]] {
        assert!(line.iter().filter(|&&c| c != WHITE).count() > 20);
        assert!(line.iter().all(|&c| c >> 24 == 255));
    }
    assert_eq!(doc.hit(p(20, 10 + one.h + 8), 0), Some(0));
    note.style.face = "Segoe UI".to_string();
    note.style.bold = false;
    assert!(doc.replace(0, note));
    assert_ne!(pixels, rendered(&doc, view));
}

#[test]
fn text_outline_background_and_clipped_output_share_the_same_pixels() {
    let mut m = Mark::new(
        Tool::Text,
        p(18, 12),
        &Style {
            color: YELLOW,
            ..Style::default()
        },
        10,
    );
    m.text = "重新编辑\nABC".into();
    let mut doc = Doc::default();
    assert!(doc.add(m.clone()));
    let view = viewport(250, 160);
    let plain = rendered(&doc, view);
    m.style.stroke = true;
    assert!(doc.replace(0, m.clone()));
    let outlined = rendered(&doc, view);
    let dark = |pixels: &[u32]| pixels.iter().filter(|&&c| ((c >> 16) & 255) < 80).count();
    assert!(dark(&outlined) > dark(&plain));
    m.style.background = true;
    assert!(doc.replace(0, m.clone()));
    let backed = rendered(&doc, view);
    assert!(dark(&backed) > dark(&outlined));
    let cropped = rendered(
        &doc,
        Rect {
            x: 40,
            y: 24,
            w: 86,
            h: 72,
        },
    );
    for y in 0..72 {
        assert_eq!(
            &cropped[y * 86..(y + 1) * 86],
            &backed[(y + 24) * 250 + 40..(y + 24) * 250 + 126]
        );
    }
    let mut preview = vec![WHITE; 250 * 160];
    assert!(doc.render(&mut preview, view, Some(&m), Some(0)));
    assert_eq!(preview, backed);
}

#[test]
fn badges_centre_the_glyph_and_offer_numbers_letters_and_hollow_rings() {
    let mut m = Mark::new(
        Tool::Count,
        p(40, 40),
        &Style {
            color: BLACK,
            fill: true,
            font: 32,
            ..Style::default()
        },
        10,
    );
    let mut doc = Doc::default();
    assert!(doc.add(m.clone()));
    let view = viewport(80, 80);
    let digits = rendered(&doc, view);
    assert_eq!(doc.hit(p(40, 40), 0), Some(0));
    assert_eq!(doc.hit(p(8, 8), 0), None);
    assert_eq!(digits[40 * 80 + 26], BLACK);
    let ink: Vec<_> = (26..54)
        .filter(|&x| (28..52).any(|y| digits[y * 80 + x] == WHITE))
        .collect();
    assert!(!ink.is_empty());
    let centre = (*ink.first().unwrap() + ink.last().unwrap()) / 2;
    assert!((38..=41).contains(&centre));
    m.style.letters = true;
    assert!(doc.replace(0, m.clone()));
    assert_ne!(rendered(&doc, view), digits);
    m.style.fill = false;
    assert!(doc.replace(0, m));
    let hollow = rendered(&doc, view);
    assert_eq!(hollow[40 * 80 + 26], WHITE);
    assert!((20..26).any(|x| hollow[40 * 80 + x] == BLACK));
}

#[test]
fn small_text_has_grayscale_antialiasing_without_colour_fringes() {
    let mut m = Mark::new(
        Tool::Text,
        p(2, 2),
        &Style {
            color: BLACK,
            font: 18,
            bold: false,
            ..Style::default()
        },
        10,
    );
    m.text = "截语 VoXnip 42".into();
    let mut doc = Doc::default();
    assert!(doc.add(m));
    let pixels = rendered(&doc, viewport(200, 40));
    assert!(pixels
        .iter()
        .all(|c| c & 255 == (c >> 8) & 255 && c & 255 == (c >> 16) & 255));
    let shades = pixels.iter().collect::<std::collections::BTreeSet<_>>();
    assert!(shades.len() > 24, "only {} shades", shades.len());
}

#[test]
fn attaching_a_note_closes_a_freehand_loop_without_moving_the_last_corner() {
    for smooth in [Smooth::Off, Smooth::Light, Smooth::Strong] {
        let mut m = noted(Tool::Pen);
        m.style.smooth = smooth;
        m.drag(p(100, 100), false);
        m.drag(p(100, 40), false);
        let mut d = Doc::default();
        assert!(d.add(m.clone()));
        assert_eq!(d.hit(p(45, 40), 0), None);
        m.close_loop();
        let closed = m.clone();
        m.close_loop();
        assert_eq!(m, closed);
        assert!(d.replace(0, m));
        assert_eq!(d.hit(p(45, 40), 0), Some(0));
        assert_eq!(d.hit(p(100, 40), 0), Some(0));
        let pixels = rendered(&d, viewport(160, 120));
        assert_eq!(pixels[40 * 160 + 45], RED);
        assert_eq!(pixels[40 * 160 + 100], RED);
        assert_eq!(pixels[75 * 160 + 60], WHITE);
    }
}

#[test]
fn a_note_and_its_body_share_one_layer_and_can_move_together_or_separately() {
    for tool in [Tool::Count, Tool::Pen] {
        let m = noted(tool);
        let body = m.body_bounds();
        let note = m.note.as_ref().unwrap().bounds();
        assert!(m.bounds().right() >= note.right() && m.bounds().x == body.x);
        assert!(body.right() < note.x);
        let mut d = Doc::default();
        assert!(d.add(m.clone()));
        assert_eq!(d.hit(p(60, 22), 1), Some(0));
        assert_eq!(d.hit(p(25, 40), 1), Some(0));
        assert_eq!(d.hit(p(50, 40), 1), None);
        let mut changed = m.clone();
        let label = changed.note.as_mut().unwrap();
        label.translate(10, 35);
        label.text = "新说明".into();
        label.at_ms = 900;
        assert_eq!(changed.body_bounds(), body);
        assert!(d.replace(0, changed));
        let new_note = d.marks()[0].note.as_ref().unwrap();
        assert_eq!(new_note.a, p(66, 55));
        assert_eq!(new_note.at_ms, 190);
        assert_eq!(d.hit(p(60, 22), 1), None);
        assert_eq!(d.hit(p(69, 58), 1), Some(0));
        d.translate(-100, 8);
        assert_eq!(d.hit(p(-31, 66), 1), Some(0));
        assert!(d.remove(0));
        assert!(d.marks().is_empty());
        assert!(d.undo());
        assert_eq!(d.marks()[0].note.as_ref().unwrap().a, p(-34, 63));
        assert!(d.undo());
        assert_eq!(d.marks()[0].note.as_ref().unwrap().a, p(-44, 28));
        assert!(d.redo());
        assert!(d.redo());
        assert!(d.marks().is_empty());
    }
}

#[test]
fn note_preview_and_export_render_in_colour_even_when_the_body_is_cropped() {
    let m = noted(Tool::Count);
    let mut d = Doc::default();
    let view = Rect {
        x: 54,
        y: 10,
        w: 130,
        h: 70,
    };
    let mut preview = vec![WHITE; 130 * 70];
    assert!(d.render(&mut preview, view, Some(&m), None));
    assert!(preview.contains(&RED));
    assert!(d.add(m));
    assert_eq!(preview, rendered(&d, view));
    assert!(d.add(block(Tool::Cover, p(54, 10), p(184, 80))));
    assert!(rendered(&d, view).iter().all(|&c| c == BLACK));
}

#[test]
fn a_note_is_only_one_text_child_and_an_empty_draft_keeps_the_body_visible() {
    let mut m = noted(Tool::Count);
    let mut d = Doc::default();
    let mut invalid = m.clone();
    invalid.tool = Tool::Rect;
    invalid.b = p(60, 90);
    assert!(!d.add(invalid));
    m.note = Some(Box::new(noted(Tool::Pen)));
    assert!(!d.add(m.clone()));
    m.note.as_mut().unwrap().tool = Tool::Text;
    m.note.as_mut().unwrap().text = "嵌套".into();
    assert!(!d.add(m));
    let mut blank = noted(Tool::Count);
    blank.note.as_mut().unwrap().text.clear();
    let mut pixels = vec![WHITE; 80 * 80];
    assert!(d.render(&mut pixels, viewport(80, 80), Some(&blank), None));
    assert!(pixels.contains(&RED));
    assert!(!d.add(blank));
}
