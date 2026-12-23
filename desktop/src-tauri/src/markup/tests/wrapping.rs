use super::*;

#[test]
fn a_small_box_prefers_wrapping_then_shrinks_without_mutating_the_source() {
    let mut m = textbox("Hello world again", 80, 130);
    let text = m.text.clone();
    let first = m.text_layout().unwrap();
    assert!(first.fits);
    assert_eq!(first.font, 24);
    assert_eq!(first.lines.len(), 3);
    assert_eq!(first.lines[1].start, 6);
    assert_eq!(first.lines[2].start, 12);
    assert_eq!(first.bounds, m.bounds());
    assert!(first.bounds.w <= 80 && first.bounds.h <= 130);
    m.text_box = Some((80, 44));
    m.fixed = true;
    let small = m.text_layout().unwrap();
    assert!(small.fits && small.font < 24 && small.font > 4);
    assert_eq!(m.style.font, 24);
    assert_eq!(m.text, text);
    assert_eq!(
        m.bounds(),
        Rect {
            x: -17,
            y: 9,
            w: 80,
            h: 44
        }
    );
    assert_eq!(small.bounds, m.bounds());
    assert!(small
        .lines
        .iter()
        .all(|l| l.x + l.width <= small.bounds.right() && l.y + l.height <= small.bounds.bottom()));
    m.text_box = Some((80, 130));
    assert_eq!(m.text_layout().unwrap().font, 24);
}

#[test]
fn blank_and_trailing_lines_keep_win32_utf16_positions() {
    let mut m = textbox("甲\r\n\r\nB\r\n", 300, 250);
    let l = m.text_layout().unwrap();
    assert_eq!(
        l.lines.iter().map(|r| (r.start, r.end)).collect::<Vec<_>>(),
        [(0, 1), (3, 3), (5, 6), (8, 8)]
    );
    assert!(l.line_height > 0);
    for i in [0, 1, 3, 5, 6, 8] {
        let q = l.caret(i);
        assert_eq!(l.hit(q), i);
    }
    assert_eq!(l.caret(2), l.caret(1));
    assert_eq!(l.caret(usize::MAX), l.caret(8));
    assert_eq!(l.selection(0, 8).len(), 3);
    assert_eq!(l.selection(8, 0), l.selection(0, 8));
    assert!(l.selection(1, 1).is_empty());
    m.text.clear();
    let empty = m.text_layout().unwrap();
    assert_eq!(empty.lines.len(), 1);
    assert_eq!(empty.caret(0), m.a);
    assert_eq!(empty.hit(p(0, 0)), 0);
}

#[test]
fn lines_and_caret_positions_never_split_graphemes() {
    use unicode_segmentation::UnicodeSegmentation;
    let text = "甲e\u{301}🤙🏻乙👨‍👩‍👧‍👦あ한글😄";
    let m = textbox(text, 58, 300);
    let l = m.text_layout().unwrap();
    assert!(l.fits);
    let mut breaks = vec![0];
    for g in text.graphemes(true) {
        breaks.push(breaks.last().unwrap() + g.encode_utf16().count());
    }
    for line in &l.lines {
        assert!(breaks.contains(&line.start) && breaks.contains(&line.end));
        assert_eq!(line.offsets.len(), line.end - line.start + 1);
        assert_eq!(line.offsets.first(), Some(&0));
        assert_eq!(line.offsets.last(), Some(&line.width));
        for x in line.x..=line.x + line.width {
            assert!(breaks.contains(&l.hit(p(x, line.y))));
        }
    }
    for &i in &breaks {
        assert_eq!(l.hit(l.caret(i)), i);
    }
    assert_eq!(l.caret(2), l.caret(1));
    assert_eq!(l.caret(4), l.caret(3));
}

#[test]
fn wraps_long_links_digits_and_cjk_without_losing_source_ranges() {
    let m = textbox(
        "标点符号，测试。\nhttps://example.org/folder/9876543210123456789\nキーボード\n안녕하세요",
        94,
        1000,
    );
    let l = m.text_layout().unwrap();
    assert!(l.fits);
    let wide: Vec<_> = m.text.encode_utf16().collect();
    let mut start = 0;
    for line in &l.lines {
        assert_eq!(start, line.start);
        let s = String::from_utf16(&wide[line.start..line.end]).unwrap();
        assert!(!s.starts_with(['，', '。']));
        assert!(line.width <= 94);
        start = line.end + usize::from(wide.get(line.end) == Some(&10));
    }
    assert_eq!(start, wide.len());
}

#[test]
fn text_padding_and_ink_stay_inside_a_fixed_box_at_all_sizes() {
    for (w, h) in [(121, 55), (53, 80), (35, 33), (190, 100)] {
        let mut m = textbox("中文 longlink\n第二行", w, h);
        m.a = p(12, 14);
        m.style.stroke = true;
        m.style.background = true;
        m.fixed = true;
        let layout = m.text_layout().unwrap();
        assert!(layout.fits, "box {w}x{h}");
        assert_eq!(layout.bounds, Rect { x: 12, y: 14, w, h });
        let mut d = Doc::default();
        assert!(d.add(m));
        let pixels = rendered(&d, viewport(240, 130));
        assert!(pixels.iter().any(|&v| v != WHITE));
        for (i, &v) in pixels.iter().enumerate() {
            let (x, y) = ((i % 240) as i32, (i / 240) as i32);
            if !(12..12 + w).contains(&x) || !(14..14 + h).contains(&y) {
                assert_eq!(v, WHITE);
            }
        }
    }
}

#[test]
fn impossible_box_reports_overflow_and_never_exports_truncated_text() {
    let mut m = textbox("这段内容必须保留\n第二行\n第三行", 1, 2);
    let raw = m.text.clone();
    let l = m.text_layout().unwrap();
    assert!(!l.fits);
    assert_eq!(l.lines.last().unwrap().end, raw.encode_utf16().count());
    assert_eq!(m.text, raw);
    m.text_box = Some((280, 200));
    let roomy = m.text_layout().unwrap();
    assert!(roomy.fits);
    assert_eq!(roomy.font, m.style.font);
}

#[test]
fn clicking_to_type_never_shrinks_or_inserts_soft_lines() {
    let mut m=textbox("single click: hello world with a long URL https://voxnip.example/1234567890\r\n\r\n尾行\r\n",30,20);
    m.text_box = None;
    m.style.font = 36;
    let l = m.text_layout().unwrap();
    assert!(l.fits);
    assert_eq!(l.font, 36);
    assert_eq!(l.lines.len(), 4);
    assert!(l.lines[0].width > 1000);
    assert_eq!(l.lines[3].start, m.text.encode_utf16().count());
    assert_eq!(l.lines[3].start, l.lines[3].end);
}

#[test]
fn a_non_fitting_draft_never_replaces_the_committed_text() {
    let mut m = textbox("原始内容", 150, 60);
    let mut doc = Doc::default();
    assert!(doc.add(m.clone()));
    let original = m.clone();
    m.text_box = Some((1, 2));
    m.text = "很长很长的一段描述".into();
    assert!(!doc.replace(0, m.clone()));
    assert!(!doc.add(m.clone()));
    assert_eq!(doc.marks(), &[original]);
    let mut note = noted(Tool::Count);
    note.note = Some(Box::new(m));
    assert!(!doc.add(note));
}

#[test]
fn caret_pixels_follow_the_same_system_layout_used_by_the_renderer() {
    use unicode_segmentation::UnicodeSegmentation;
    let mut m = textbox(
        "VoXnip 12345 中文\r\n空行后\n\nA\tB e\u{301} 😊👨‍👩‍👧‍👦",
        260,
        400,
    );
    m.fixed = true;
    m.style.stroke = true;
    let shape = m.shaped().unwrap();
    let layout = m.text_layout().unwrap();
    let mut pos = 0;
    for g in m.text.graphemes(true) {
        let mut x = 0.;
        let mut y = 0.;
        let mut metrics = Default::default();
        unsafe {
            shape
                .native
                .HitTestTextPosition(pos as u32, false, &mut x, &mut y, &mut metrics)
                .unwrap();
        }
        let caret = layout.caret(pos);
        assert!(
            (caret.x - shape.origin.x).abs_diff(x.round() as i32) <= 1,
            "{g} at {pos}: {caret:?} vs {x}"
        );
        // A fallback face may start below the top of the row when another
        // glyph (e.g. an emoji) has a taller ascent. Keep one caret per row.
        let row = layout.lines.iter().find(|l| l.y == caret.y).unwrap();
        let top = (row.y - shape.origin.y) as f32;
        assert!(y >= top - 1. && y + metrics.height <= top + row.height as f32 + 1.);
        pos += g.encode_utf16().count();
    }
}

#[test]
fn selection_rectangles_stay_inside_the_frame_when_a_whole_line_is_selected() {
    let mut m = textbox("中文\r\n\r\n编号", 48, 200);
    m.fixed = true;
    let layout = m.text_layout().unwrap();
    let selection = layout.selection(0, usize::MAX);
    assert_eq!(selection.len(), 3);
    for r in selection {
        assert!(r.x >= layout.bounds.x && r.right() <= layout.bounds.right());
        assert!(r.y >= layout.bounds.y && r.bottom() <= layout.bounds.bottom());
    }
}

#[test]
fn short_last_note_line_is_rebalanced_without_changing_text_or_size() {
    let phrase = "请把图片右上角的按钮改成蓝色，再把下面的文字放大一点。";
    let mut note = textbox(phrase, 416, 170);
    note.style.font = 32;
    let l = note.text_layout().unwrap();
    assert_eq!(note.text, phrase);
    assert!(l.fits);
    assert_eq!(l.font, 32);
    let shortest = l.lines.iter().map(|x| x.width).min().unwrap();
    let longest = l.lines.iter().map(|x| x.width).max().unwrap();
    assert!(
        shortest * 2 >= longest,
        "不应只在最后一行放两三个字：{shortest}/{longest}"
    );
    assert_eq!(l.lines.last().unwrap().end, phrase.encode_utf16().count());
    note.text_box = None;
    assert_eq!(note.text_layout().unwrap().lines.len(), 1);
}

#[test]
fn fixed_caption_preserves_a_number_with_its_unit_and_closing_punctuation() {
    for (text, unit, w, h) in [
        (
            "请将这行标题向左移动 16 像素，英文和数字保持同一行。",
            "16 像素，",
            400,
            109,
        ),
        (
            "把按钮高度调为 36 像素，宽度保持不变。",
            "36 像素，",
            350,
            110,
        ),
        (
            "把标题整体右移 24 px，再将字号改为 18 pt。",
            "24 px，",
            280,
            100,
        ),
        ("上传 12.5 MB 的照片，保持宽度不变。", "12.5 MB", 400, 109),
        (
            "检查 3.5 公里路线，预计需要 25 分钟。",
            "25 分钟。",
            310,
            105,
        ),
        (
            "边距从 20 毫米调整到 32 厘米，标明尺寸。",
            "32 厘米，",
            400,
            109,
        ),
    ] {
        let m = fixed_caption(text, w, h);
        let lines = caption_lines(&m);
        assert!(
            lines.iter().any(|s| s.contains(unit)),
            "{unit} split across {lines:?}"
        );
        let l = m.text_layout().unwrap();
        assert!(l.fits && l.font >= 16);
        assert_eq!(m.text, text);
        assert_eq!(lines.concat(), text);
        assert!(lines
            .iter()
            .all(|line| !line.starts_with(['，', '。', '！', '？', '）'])
                && !line.ends_with(['（', '“'])));
        for row in &l.lines {
            assert_eq!(l.hit(l.caret(row.start)), row.start);
            assert!(row.width <= w && row.y + row.height <= m.a.y + h);
        }
    }
}

#[test]
fn caption_reflows_chinese_words_without_breaking_manual_lines() {
    let sentence = "请把图片右上角的按钮改成蓝色，再把下面的文字放大一点。";
    let m = fixed_caption(sentence, 350, 110);
    let lines = caption_lines(&m);
    assert!(lines.iter().any(|s| s.contains("按钮")), "{lines:?}");
    assert!(lines.iter().any(|s| s.contains("下面")), "{lines:?}");
    let raw = "原值为 16\r\n像素，现改为 18 px。\r\n\r\n尾行。";
    let mut manual = fixed_caption(raw, 400, 190);
    assert_eq!(
        caption_lines(&manual),
        ["原值为 16", "像素，现改为 18 px。", "", "尾行。"]
    );
    manual.text_box = None;
    manual.fixed = false;
    manual.style.font = 36;
    assert_eq!(manual.text_layout().unwrap().font, 36);
    assert_eq!(manual.text, raw);
}

#[test]
fn an_unavoidable_split_in_a_tiny_box_still_fits_and_keeps_every_character() {
    let m = fixed_caption("98.5 千米，18 px", 24, 38);
    assert!(m.text_layout().unwrap().fits);
    assert_eq!(caption_lines(&m).concat(), m.text);
}

#[test]
fn chinese_words_after_mixed_units_move_as_a_whole_without_rewriting_indices() {
    let m = fixed_caption("上传 12.5 MB 的照片，保持宽度不变。", 400, 109);
    let l = m.text_layout().unwrap();
    let lines = caption_lines(&m);
    assert!(lines.iter().any(|s| s.contains("照片")), "{lines:?}");
    for row in &l.lines {
        for i in row.start..row.end {
            assert_eq!(l.hit(l.caret(i)), i, "{i} in {lines:?}");
        }
    }
}

#[test]
fn dictated_notes_keep_colour_words_together_when_there_is_room() {
    let phrase = "请把图片右上角的按钮改成蓝色，再把下面的文字放大一点。";
    let mut mark = textbox(phrase, 480, 160);
    mark.style.font = 32;
    mark.style.stroke = true;
    mark.style.bold = true;
    mark.fixed = false;
    let layout = mark.text_layout().unwrap();
    let split = phrase.split_once("色").unwrap().0.encode_utf16().count();
    assert!(layout.fits && layout.font >= 28);
    assert!(
        layout.lines.iter().all(|l| l.end != split),
        "圈注自动排版将蓝色拆成了两行"
    );
    assert_eq!(mark.text, phrase);
}
