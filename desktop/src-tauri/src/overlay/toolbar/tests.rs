use super::*;
use crate::{config::Config, markup::Doc};

fn fixture() -> (Options, Board) {
    let o = Config::default().options();
    let b = Board::new(Doc::default(), &o.editor, o.accent);
    (o, b)
}

#[test]
fn toolbar_and_variants_never_leave_the_active_work_area() {
    let (options, mut board) = fixture();
    board.choose(ToolId::Arrow, Variant::Polyline);
    for dpi in [96, 120, 144, 192] {
        for width in [768, 1280, 2560] {
            let area = Area::new(1640, 50, width, 1130);
            let screen = Screen {
                full: area,
                work: area.inset(24),
                dpi,
            };
            for crop in [
                area,
                Area::new(area.right() - 7, 1112, 7, 20),
                Area::new(800, 160, 3200, 400),
            ] {
                board.doc.set_crop(Some(crop.into()));
                let ui = ToolsUi {
                    menu: Some(Cmd::Choose(ToolId::Arrow)),
                    ..Default::default()
                };
                let panels = ui.layout(&board, &options, screen);
                assert_eq!(panels.len(), 3);
                for panel in &panels {
                    assert_eq!(panel.rect.intersection(screen.work), Some(panel.rect));
                    for item in &panel.items {
                        assert_eq!(item.rect.intersection(panel.rect), Some(item.rect));
                    }
                }
                assert!(panels[0].rect.intersection(panels[1].rect).is_none());
                assert!(panels[0].items.iter().any(|b| b.cmd == Cmd::Done));
                assert!(panels[2]
                    .items
                    .iter()
                    .any(|b| b.cmd == Cmd::Variant(ToolId::Arrow, Variant::Polyline)));
            }
        }
    }
}

#[test]
fn toolbar_order_visibility_and_note_groups_use_the_same_selection() {
    let (mut options, mut board) = fixture();
    options.editor.order.swap(0, 4);
    options.editor.invisible.push(ToolId::Erase);
    let screen = Screen::test();
    board
        .doc
        .set_crop(Some(Area::new(760, 200, 530, 330).into()));
    let mut ui = ToolsUi::default();
    for id in [ToolId::Pen, ToolId::Count] {
        ui.menu = Some(Cmd::Choose(id));
        let p = ui.layout(&board, &options, screen);
        assert_eq!(
            p[0].items
                .iter()
                .find(|b| matches!(b.cmd, Cmd::Choose(_)))
                .unwrap()
                .cmd,
            Cmd::Choose(ToolId::Pen)
        );
        assert!(!p[0]
            .items
            .iter()
            .any(|b| b.cmd == Cmd::Choose(ToolId::Erase)));
        for variant in [Variant::Plain, Variant::Voice, Variant::Text] {
            assert!(p
                .last()
                .unwrap()
                .items
                .iter()
                .any(|b| b.cmd == Cmd::Variant(id, variant)));
        }
    }
}

#[test]
fn compact_requires_a_text_draft_and_confirmed_plugin() {
    let (options, mut b) = fixture();
    let mut ui = ToolsUi::default();
    b.doc.set_crop(Some(Area::new(200, 250, 660, 350).into()));
    b.choose(ToolId::Text, Variant::Plain);
    let has = |ui: &ToolsUi, b: &Board| {
        ui.layout(b, &options, Screen::test())
            .iter()
            .flat_map(|p| &p.items)
            .any(|i| i.cmd == Cmd::Agent(crate::compact::Task::Shorten))
    };
    assert!(!has(&ui, &b));
    b.begin(Point(400, 300), 10);
    b.start_text(10);
    b.update_text("请把这行话变得更短".into());
    assert!(!has(&ui, &b));
    ui.agent = Some(crate::compact::Settings {
        compact: false,
        correct: false,
        language: "en".into(),
        min_font: 12,
        keep_warm: true,
        cpu_only: false,
    });
    assert!(!has(&ui, &b));
    ui.agent.as_mut().unwrap().compact = true;
    assert!(has(&ui, &b));
    b.commit_text();
    assert!(!has(&ui, &b));
}
