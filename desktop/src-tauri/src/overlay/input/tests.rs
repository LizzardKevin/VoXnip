use super::*;
use crate::markup::Style;

fn initial() -> Snapshot {
    Snapshot {
        audio: None,
        text: String::new(),
        style: Style::default(),
        a: crate::markup::Point::default(),
        frame: None,
        selection: (0, 0),
    }
}

#[test]
fn enter_and_escape_are_scoped_to_typing_and_composition() {
    assert_eq!(route(VK_RETURN, false, false, false), EditKey::Pass);
    assert_eq!(route(VK_RETURN, true, false, false), EditKey::Finish);
    assert_eq!(route(VK_ESCAPE, false, false, false), EditKey::Finish);
    for key in [VK_ESCAPE, VK_RETURN, VK_BACK, VK_C, VK_M, VK_Z, VK_A] {
        assert_eq!(route(key, true, false, true), EditKey::Pass);
    }
    assert_eq!(route(VK_Z, true, false, false), EditKey::Undo);
    assert_eq!(route(VK_Z, true, true, false), EditKey::Redo);
}

#[test]
fn writing_and_compact_preserve_separate_undo_boundaries() {
    let mut h = TypingHistory::new(initial());
    let mut v = initial();
    for word in ["请", "请把", "请把这个按钮向左移动 20px"] {
        v.text = word.into();
        h.observe(v.clone(), true);
    }
    v.text = "按钮左移 20px".into();
    h.observe(v.clone(), false);
    assert_eq!(h.step(false).unwrap().text, "请把这个按钮向左移动 20px");
    assert_eq!(h.step(false).unwrap().text, "");
    assert!(h.step(false).is_none());
    assert!(h.at_start());
    assert!(h.step(true).is_some());
    assert_eq!(h.step(true).unwrap().text, v.text);
    for n in 1..=37 {
        v.text = n.to_string();
        h.observe(v.clone(), false);
    }
    for _ in 0..20 {
        assert!(h.step(false).is_some())
    }
    assert!(h.step(false).is_none());
    assert!(
        !h.at_start(),
        "二十步以外的内容应保留，不能连同文本框一起撤走"
    );
}

#[test]
fn compact_is_one_whole_box_edit_even_with_a_partial_utf16_selection() {
    for count in [1, 15] {
        let mut original = initial();
        original.text = "请帮我把按钮向右移动 10px。\r\n不要改颜色。🎨".repeat(count);
        let end = original.text.encode_utf16().count();
        original.selection = (end, end - 2);
        let mut h = TypingHistory::new(original.clone());
        let mut result = original.clone();
        result.text = "按钮右移 10px，颜色不变。🎨".repeat(count);
        let caret = result.text.encode_utf16().count();
        result.selection = (caret, caret);
        h.observe(result.clone(), false);
        let mut typed = result.clone();
        typed.text.push('好');
        h.observe(typed, true);
        assert_eq!(h.step(false).unwrap().text, result.text);
        let restored = h.step(false).unwrap();
        assert_eq!(restored.text, original.text);
        assert_eq!(restored.selection, original.selection);
        assert!(h.at_start());
        assert_eq!(h.step(true).unwrap().text, result.text);
    }
}

#[test]
fn accepted_transcript_uses_windows_line_breaks_without_duplicate_returns() {
    assert_eq!(
        windows_text("Hello\r\nNew\nline\rEnd"),
        "Hello\r\nNew\r\nline\r\nEnd"
    );
}
