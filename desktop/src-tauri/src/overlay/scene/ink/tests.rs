use super::*;

#[test]
fn shape_filter_keeps_the_next_character() {
    let mut m = Mark::new(Tool::Pen, Point(1, 2).into(), &Default::default(), 0);
    m.drag(Point(93, 3).into(), false);
    assert!(group::diagram(&[m.clone()], Area::new(1, 2, 93, 2)));
    m.drag(Point(16, 82).into(), false);
    assert!(!group::diagram(&[m], Area::new(1, 2, 93, 81)));
}

fn with_word(check: impl FnOnce(&mut Scene)) {
    let mut o = crate::config::Config::default().options();
    o.editor.handwriting = Handwriting::Prompt;
    let mut s = Scene::new(
        std::ptr::null_mut(),
        Area::new(0, 0, 1600, 950),
        Point(220, 180),
        &o,
        Doc::default(),
        false,
    );
    s.board
        .doc
        .set_crop(Some(Area::new(50, 50, 1100, 650).into()));
    s.command(Cmd::Choose(ToolId::Pen)).unwrap();
    for x in [160, 210] {
        s.press(Point(x, 160), false, 0).unwrap();
        s.move_to(Point(x + 36, 160));
        s.release(Point(x + 10, 220)).unwrap();
    }
    check(&mut s)
}

fn answer() -> Reading {
    Reading {
        candidates: vec!["77".into(), "TT".into()],
        confident: true,
    }
}

#[test]
fn suggestions_are_temporary_and_f2_is_a_single_undoable_edit() {
    with_word(|s| {
        assert_eq!(s.ink.line.unwrap().end - s.ink.line.unwrap().first, 2);
        let before = s.board.doc.marks().to_vec();
        s.offer_ink(answer(), Handwriting::Prompt);
        let rect = s.ink_prompt().unwrap().area;
        assert!(s.panels.iter().all(|p| rect.intersection(p.rect).is_none()));
        assert_eq!(s.board.doc.notes(), "");
        s.ink_action(InkAction::Next);
        s.key(VK_F2, false).unwrap();
        assert_eq!(s.board.doc.notes(), "TT");
        assert_eq!(s.board.doc.marks().len(), 1);
        assert_eq!(s.board.doc.marks()[0].style.color, before[0].style.color);
        assert!(s.ink_prompt().is_none());
        s.command(Cmd::Undo).unwrap();
        assert_eq!(s.board.doc.marks(), before);
        s.command(Cmd::Redo).unwrap();
        assert_eq!(s.board.doc.notes(), "TT");
    });
}
#[test]
fn escape_dismisses_only_the_suggestion_and_new_ink_invalidates_old_replies() {
    with_word(|s| {
        s.offer_ink(answer(), Handwriting::Prompt);
        assert_eq!(s.key(VK_ESCAPE, false).unwrap(), Next::Stay);
        assert!(s.ink_prompt().is_none());
        assert_eq!(s.board.doc.marks().len(), 2);
        s.press(Point(260, 160), false, 0).unwrap();
        s.move_to(Point(295, 160));
        s.release(Point(288, 224)).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        s.ink.phase = Phase::Reading(rx);
        s.press(Point(304, 151), false, 0).unwrap();
        assert!(tx.send(Some(answer())).is_err());
        s.release(Point(300, 190)).unwrap();
        s.command(Cmd::Choose(ToolId::Rect)).unwrap();
        assert!(s.ink.line.is_none());
    })
}

#[test]
fn automatic_conversion_requires_confidence_and_preserves_unrelated_marks() {
    with_word(|s| {
        s.press(Point(820, 310), false, 0).unwrap();
        s.move_to(Point(858, 310));
        s.release(Point(843, 365)).unwrap();
        assert_eq!(s.ink.line.unwrap().first, 2);
        s.offer_ink(
            Reading {
                confident: false,
                ..answer()
            },
            Handwriting::Auto,
        );
        assert_eq!(s.board.doc.marks().len(), 3);
        assert!(s.ink_prompt().is_some());
        s.offer_ink(answer(), Handwriting::Auto);
        assert_eq!(s.board.doc.marks()[0].tool, Tool::Pen);
        assert_eq!(s.board.doc.marks()[2].tool, Tool::Text);
        assert_eq!(s.board.doc.notes(), "77");
    })
}

#[test]
fn drawing_gestures_are_not_words() {
    for (paths, w, h) in [
        (
            vec![vec![(0, 0), (85, 0), (85, 65), (0, 65), (0, 0)]],
            86,
            66,
        ),
        (
            vec![
                vec![(0, 20), (150, 20)],
                vec![(127, 0), (150, 20), (127, 40)],
            ],
            151,
            41,
        ),
        (vec![vec![(0, 21), (14, 42), (49, 0)]], 50, 43),
        (vec![vec![(0, 0), (52, 52)], vec![(0, 52), (52, 0)]], 53, 53),
    ] {
        let mut marks = Vec::new();
        for path in paths {
            let mut m = Mark::new(
                Tool::Pen,
                Point(path[0].0, path[0].1).into(),
                &Default::default(),
                0,
            );
            for &(x, y) in &path[1..] {
                m.drag(Point(x, y).into(), false)
            }
            marks.push(m);
        }
        assert!(group::diagram(&marks, Area::new(0, 0, w, h)));
    }
}
