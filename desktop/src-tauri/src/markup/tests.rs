use super::*;
mod document;
mod geometry;
mod labels;
mod redaction;
mod wrapping;

fn p(x: i32, y: i32) -> Point {
    Point { x, y }
}
fn viewport(w: i32, h: i32) -> Rect {
    Rect { x: 0, y: 0, w, h }
}
fn gesture(tool: Tool, a: Point, b: Point, color: u32) -> Mark {
    let mut m = Mark::new(
        tool,
        a,
        &Style {
            color,
            ..Style::default()
        },
        130,
    );
    m.drag(b, false);
    m
}
const RED: u32 = 0xffec1832;
const YELLOW: u32 = 0xffffde30;
const WHITE: u32 = 0xffffffff;
const BLACK: u32 = 0xff000000;

fn rendered(doc: &Doc, view: Rect) -> Vec<u32> {
    let mut pixels = vec![WHITE; (view.w * view.h) as usize];
    assert!(doc.render(&mut pixels, view, None, None));
    pixels
}

fn block(tool: Tool, a: Point, b: Point) -> Mark {
    let mut m = gesture(tool, a, b, BLACK);
    m.straight();
    m
}

fn noted(tool: Tool) -> Mark {
    let mut body = gesture(tool, p(25, 40), p(25, 100), RED);
    let mut text = Mark::new(Tool::Text, p(56, 20), &body.style, 190);
    text.text = "说明".into();
    body.note = Some(Box::new(text));
    body
}

fn textbox(s: &str, w: i32, h: i32) -> Mark {
    let mut m = Mark::new(
        Tool::Text,
        p(-17, 9),
        &Style {
            color: BLACK,
            bold: false,
            font: 24,
            ..Style::default()
        },
        21,
    );
    m.text = s.into();
    m.text_box = Some((w, h));
    m
}

fn fixed_caption(text: &str, w: i32, h: i32) -> Mark {
    let mut m = textbox(text, w, h);
    m.fixed = true;
    m.style.bold = true;
    m.style.font = h;
    m
}

fn caption_lines(m: &Mark) -> Vec<String> {
    let units: Vec<_> = m.text.encode_utf16().collect();
    m.text_layout()
        .unwrap()
        .lines
        .iter()
        .map(|l| String::from_utf16(&units[l.start..l.end]).unwrap())
        .collect()
}

#[test]
fn converting_many_strokes_is_one_edit_and_translates_when_pinned() {
    let mut doc = Doc::default();
    let before = gesture(Tool::Arrow, p(22, 40), p(39, 68), RED);
    doc.add(before.clone());
    for n in 0..24 {
        let mut mark = gesture(Tool::Pen, p(60 + n, 42), p(65 + n, 80), RED);
        mark.at_ms = 43 + n as u64;
        doc.add(mark);
    }
    let point = doc.history_point();
    let mut text = Mark::new(Tool::Text, p(65, 43), &Style::default(), 5000);
    text.text = "改".into();
    assert!(!doc.convert_ink(point, 0, text.clone()));
    let old = doc.marks().to_vec();
    assert!(doc.convert_ink(point, 1, text.clone()));
    assert_eq!(doc.marks().len(), 2);
    assert_eq!(doc.marks()[0], before);
    assert_eq!(doc.marks()[1].at_ms, 43);
    assert_eq!(doc.marks()[1].style.color, RED);
    assert!(!doc.convert_ink(point, 1, text.clone()));
    assert!(doc.undo());
    assert_eq!(doc.marks(), old);
    doc.translate(-15, -22);
    assert!(doc.redo());
    assert_eq!(doc.marks()[1].a, p(50, 21));
    assert!(doc.undo());
    assert_eq!(doc.marks()[1].a, p(45, 20));
    doc.add(gesture(Tool::Pen, p(90, 45), p(90, 55), RED));
    assert!(!doc.convert_ink(point, 1, text));
}
