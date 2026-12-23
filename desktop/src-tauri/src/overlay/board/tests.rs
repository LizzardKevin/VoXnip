use super::*;

#[test]
fn default_number_and_free_label_share_smaller_size() {
    let mut b = board();
    b.choose(ToolId::Count, Variant::Plain);
    b.begin(Point(120, 120), 10);
    let m = b.showing().unwrap();
    assert_eq!(m.style.font, 24);
    assert_eq!(m.body_bounds().w, 28);
}

fn board() -> Board {
    let mut b = Board::new(Doc::default(), &Editor::default(), 0xc4f678);
    b.doc.set_crop(Some(Area::new(0, 0, 1000, 700).into()));
    b
}
fn draw(board: &mut Board, a: Point, b: Point) -> Follow {
    board.begin(a, 100);
    board.drag(b, false);
    board.finish_stroke(230)
}

#[test]
fn changing_the_next_pen_color_does_not_recolor_a_finished_stroke() {
    let mut b = board();
    b.choose(ToolId::Pen, Variant::Plain);
    b.set(Param::Color(0xf86c6c));
    draw(&mut b, Point(15, 50), Point(180, 50));
    b.set(Param::Color(0xf8d45f));
    draw(&mut b, Point(10, 80), Point(160, 80));
    assert_eq!(b.doc.marks()[0].style.color, 0xf86c6c);
    assert_eq!(b.doc.marks()[1].style.color, 0xf8d45f);
    assert!(b.focus.is_none());
    b.choose(ToolId::Move, Variant::Plain);
    b.focus = Some(0);
    b.set(Param::Color(0x41ca76));
    assert_eq!(b.doc.marks()[0].style.color, 0x41ca76);
    b.undo();
    assert_eq!(b.doc.marks()[0].style.color, 0xf86c6c);
    b.choose(ToolId::Pen, Variant::Plain);
    assert_eq!(b.style().color, 0xf8d45f);
}

#[test]
fn both_note_tools_form_one_edit_and_keep_their_color() {
    for id in [ToolId::Pen, ToolId::Count] {
        for (variant, follow) in [
            (Variant::Text, Follow::Text),
            (Variant::Voice, Follow::Voice),
        ] {
            let mut b = board();
            b.choose(id, variant);
            b.set(Param::Color(0x4455dd));
            b.begin(Point(200, 200), 18);
            if id == ToolId::Pen {
                for p in [Point(230, 222), Point(235, 251), Point(200, 248)] {
                    b.drag(p, false)
                }
            }
            assert_eq!(b.finish_stroke(21), follow);
            b.update_text("按钮右移 8 px".into());
            assert!(b.commit_text());
            let m = &b.doc.marks()[0];
            let label = m.note.as_ref().unwrap();
            if id == ToolId::Pen {
                assert_eq!(m.points.first(), m.points.last());
            }
            assert_eq!(label.style.color, 0x4455dd);
            assert_eq!(label.text, "按钮右移 8 px");
            assert!(label.a.x >= m.body_bounds().x + m.body_bounds().w);
            b.undo();
            assert!(b.doc.marks().is_empty());
            b.redo();
            assert_eq!(b.doc.marks().len(), 1);
        }
    }
}

#[test]
fn text_click_keeps_manual_size_and_drag_fits_without_exiting() {
    let mut b = board();
    b.choose(ToolId::Text, Variant::Plain);
    assert_eq!(draw(&mut b, Point(300, 72), Point(300, 72)), Follow::Text);
    b.update_text("一行\r\n另一行\r\n".into());
    let txt = b.text().unwrap();
    assert!(!txt.fixed && txt.text_box.is_none());
    assert_eq!(txt.text_layout().unwrap().font, 24);
    assert_eq!(txt.text_layout().unwrap().lines.len(), 3);
    assert!(b.commit_text());
    assert_eq!(draw(&mut b, Point(220, 90), Point(44, 22)), Follow::Text);
    b.update_text("请将第 2 个图标向左移动 16 像素，底部保持对齐。".into());
    let txt = b.text().unwrap();
    assert!(txt.fixed);
    let layout = txt.text_layout().unwrap();
    assert_eq!((layout.bounds.w, layout.bounds.h), (176, 68));
    assert!(layout.fits && layout.lines.len() > 1);
    assert!(b.commit_text());
    assert!(b.doc.crop().is_some());
    b.undo();
    assert_eq!(b.doc.marks()[0].text, "一行\r\n另一行\r\n");
}

#[test]
fn polyline_preview_is_not_a_vertex_or_a_history_entry() {
    let mut b = board();
    b.choose(ToolId::Arrow, Variant::Polyline);
    b.begin(Point(65, 55), 10);
    b.vertex(Point(161, 60), true);
    b.preview_vertex(Point(175, 122), false);
    b.preview_vertex(Point(190, 115), false);
    assert_eq!(b.draft.as_ref().unwrap().mark.points.len(), 2);
    assert!(b.doc.marks().is_empty());
    b.vertex(Point(190, 115), false);
    b.undo();
    assert_eq!(b.draft.as_ref().unwrap().mark.points.len(), 2);
    b.redo();
    b.end_polyline();
    assert_eq!(b.doc.marks()[0].points.len(), 3);
    assert_eq!(b.doc.marks()[0].points[1].y, 55);
    b.undo();
    assert!(b.doc.marks().is_empty());
    assert!(b.doc.crop().is_some());
}

#[test]
fn line_and_redaction_hold_never_convert_an_earlier_mark() {
    let mut b = board();
    for id in [ToolId::Pen, ToolId::Blur] {
        b.choose(id, Variant::Plain);
        draw(&mut b, Point(50, 35), Point(80, 100));
        b.begin(Point(45, 56), 55);
        b.straight();
        b.drag(Point(222, 122), false);
        b.finish_stroke(1600);
    }
    let m = b.doc.marks();
    assert!(!m[0].points.is_empty() && m[1].points.is_empty());
    assert!(!m[2].points.is_empty() && m[3].points.is_empty());
}

#[test]
fn choose_free_space_before_putting_a_note_over_text() {
    let mut b = board();
    b.choose(ToolId::Text, Variant::Plain);
    draw(&mut b, Point(420, 180), Point(820, 290));
    b.update_text("标题向左移动 16 像素".into());
    b.commit_text();
    let old: Area = b.doc.marks()[0].body_bounds().into();
    b.choose(ToolId::Pen, Variant::Text);
    b.begin(Point(110, 210), 10);
    for p in [
        Point(300, 180),
        Point(302, 299),
        Point(182, 318),
        Point(110, 278),
    ] {
        b.drag(p, false);
    }
    b.finish_stroke(120);
    b.update_text("移到左侧".into());
    let note = Area::from(b.text().unwrap().body_bounds());
    assert_eq!(old.intersection(note), None);
    assert!(b.text_fits());
}

fn note(board: &mut Board, id: ToolId, variant: Variant, text: &str) {
    board.choose(id, variant);
    let expected = board.style().color;
    board.begin(Point(140, 150), 50);
    if id == ToolId::Pen {
        for at in [Point(210, 150), Point(210, 220), Point(140, 220)] {
            board.drag(at, false);
        }
    }
    board.finish_stroke(80);
    assert_eq!(board.text().unwrap().style.color, expected);
    board.update_text(text.into());
    assert!(board.commit_text());
    let m = board.doc.marks().last().unwrap();
    assert_eq!(m.style.color, expected);
    assert!(m
        .note
        .as_deref()
        .is_none_or(|label| label.style.color == expected));
}

#[test]
fn shared_note_colors_follow_palette_and_history_not_mouse_down() {
    let mut b = board();
    let swatches = b.tools.palette;
    for i in 0..8 {
        let kind = [ToolId::Count, ToolId::Pen][i % 2];
        let variant = if i % 4 < 2 {
            Variant::Text
        } else {
            Variant::Voice
        };
        note(&mut b, kind, variant, if i == 2 { "" } else { "示例" });
        assert_eq!(b.doc.marks()[i].style.color, swatches[i % 6]);
    }
    b.undo();
    assert_eq!(b.style().color, swatches[1]);
    b.redo();
    assert_eq!(b.style().color, swatches[2]);
    b.begin(Point(50, 50), 100);
    b.cancel();
    assert_eq!(b.style().color, swatches[2]);
    b.choose(ToolId::Pen, Variant::Plain);
    assert_eq!(b.style().color, swatches[0]);
    draw(&mut b, Point(10, 25), Point(200, 50));
    b.choose(ToolId::Count, Variant::Plain);
    assert_eq!(b.style().color, swatches[0]);
    note(&mut b, ToolId::Count, Variant::Text, "继续");
    assert_eq!(b.doc.marks().last().unwrap().style.color, swatches[2]);
}

#[test]
fn changing_a_group_from_the_label_or_body_always_updates_both_without_bleeding() {
    for id in [ToolId::Pen, ToolId::Count] {
        let mut b = board();
        note(&mut b, id, Variant::Voice, "第一组");
        let first = b.doc.marks()[0].clone();
        b.set(Param::Color(0x020406));
        note(&mut b, id, Variant::Text, "第二组");
        let check = |b: &Board, c| {
            assert_eq!(b.doc.marks()[0], first);
            let group = &b.doc.marks()[1];
            assert_eq!(group.style.color, c);
            assert_eq!(group.note.as_ref().unwrap().style.color, c);
        };
        check(&b, 0x020406);
        assert_ne!(b.style().color, 0x020406);
        assert!(b.edit_text(1));
        b.set(Param::Color(0x2a58b0));
        assert_eq!(b.showing().unwrap().style.color, 0x2a58b0);
        assert_eq!(b.text().unwrap().style.color, 0x2a58b0);
        assert!(b.commit_text());
        check(&b, 0x2a58b0);
        b.set(Param::Color(0xb88f50));
        check(&b, 0xb88f50);
        b.undo();
        check(&b, 0x2a58b0);
        b.undo();
        check(&b, 0x020406);
        b.redo();
        check(&b, 0x2a58b0);
        b.redo();
        check(&b, 0xb88f50);
    }
}

#[test]
fn custom_swatches_skip_duplicates_and_disabled_rotation_keeps_manual_ink() {
    let mut prefs = Editor {
        ink: 1,
        ..Default::default()
    };
    prefs.pens[2] = prefs.pens[1].clone();
    let mut b = Board::new(Doc::default(), &prefs, 0xff00ff);
    b.doc.set_crop(Some(Area::new(0, 0, 900, 640).into()));
    note(&mut b, ToolId::Pen, Variant::Text, "红");
    note(&mut b, ToolId::Count, Variant::Voice, "下一种");
    assert_eq!(b.doc.marks()[0].style.color, b.tools.palette[1]);
    assert_eq!(b.doc.marks()[1].style.color, b.tools.palette[3]);
    prefs.cycle_note_colors = false;
    let mut b = Board::new(b.doc, &prefs, 0xff00ff);
    b.choose(ToolId::Count, Variant::Text);
    b.set(Param::Color(0xa157af));
    for variant in [Variant::Text, Variant::Voice] {
        note(&mut b, ToolId::Count, variant, "同色");
        assert_eq!(b.doc.marks().last().unwrap().style.color, 0xa157af);
    }
}
